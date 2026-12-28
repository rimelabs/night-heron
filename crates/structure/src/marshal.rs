//! Wire ⇄ typed structure: the marshalling contract between
//! `night_heron_quark` nodes and [`Node`].

use std::collections::HashMap;

use night_heron_quark as quark;

use crate::hint::Hint;
use crate::node::*;
use crate::schema::{self, Cardinality, ChildKind, ValueKind, Vocabulary};
use crate::unit::Unit;
use crate::vocabulary::*;

/// How to treat a wire member the schema does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Strictness {
    /// Strict validation: any unknown member is an error.
    #[default]
    Strict,
    /// Lenient runtime parsing: unknown non-signature members land in
    /// `Node::extra`.
    Lenient,
}

/// Why a wire node could not become a typed node.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarshalError {
    /// A field the type does not declare. Signature-bearing names are an
    /// error in every mode (they could silently merge two readings).
    #[error("{type_name} has no field {field:?}{}", if *.signature_bearing { " (signature-bearing)" } else { "" })]
    UnknownField {
        /// Type.
        type_name: String,
        /// Field.
        field: String,
        /// Whether some type declares the name by value.
        signature_bearing: bool,
    },
    /// A derived field (computed by the marshaller, never on the wire) that
    /// a grammar emitted anyway.
    #[error("{type_name}.{field} is derived; a grammar never emits it")]
    DerivedFieldEmitted {
        /// Type.
        type_name: String,
        /// Field.
        field: String,
    },
    /// An attribute name the schema does not declare at all.
    #[error("attribute {attribute:?} on {type_name} is not in the schema")]
    UnknownAttribute {
        /// Type.
        type_name: String,
        /// Attribute.
        attribute: String,
    },
    /// A declared attribute the type may not carry.
    #[error("{type_name} may not carry attribute {attribute:?}")]
    AttributeNotDeclaredForType {
        /// Type.
        type_name: String,
        /// Attribute.
        attribute: String,
    },
    /// Text where a node is required, or a node where text is.
    #[error("{type_name}.{field} expects {expected}")]
    WrongValueKind {
        /// Type.
        type_name: String,
        /// Field.
        field: String,
        /// "text" or "node".
        expected: &'static str,
    },
    /// A nested node of the wrong type.
    #[error("{type_name}.{field} expects a {expected} node, found {found}")]
    WrongChildType {
        /// Type.
        type_name: String,
        /// Field.
        field: String,
        /// Expected type name.
        expected: &'static str,
        /// Found type name.
        found: String,
    },
    /// A singular field seen twice (never "last wins").
    #[error("{type_name}.{field} is singular but repeated")]
    RepeatedSingular {
        /// Type.
        type_name: String,
        /// Field.
        field: String,
    },
    /// A closed field whose value is not in the vocabulary.
    #[error("{type_name}.{field} value {value:?} is not in the vocabulary")]
    ClosedValueNotInVocabulary {
        /// Type.
        type_name: String,
        /// Field or attribute.
        field: String,
        /// The value.
        value: String,
    },
    /// A field the typed structure requires.
    #[error("{type_name} is missing {field}")]
    MissingField {
        /// Type.
        type_name: String,
        /// Field.
        field: String,
    },
    /// Text that is not UTF-8.
    #[error("{type_name}.{field} is not valid UTF-8")]
    InvalidUtf8 {
        /// Type.
        type_name: String,
        /// Field or attribute.
        field: String,
    },
    /// A value containing a NUL: the wire carries none (label 0 is epsilon).
    #[error("{type_name}.{field} value contains a NUL")]
    NulInValue {
        /// Type.
        type_name: String,
        /// Field or attribute.
        field: String,
    },
    /// A value containing a `White_Space` code point (E9): values are
    /// whitespace-free; anything multi-part is a repeated field.
    #[error("{type_name}.{field} value {value:?} contains whitespace")]
    WhitespaceInValue {
        /// Type.
        type_name: String,
        /// Field or attribute.
        field: String,
        /// The value.
        value: String,
    },
    /// A distributing field (unit, magnitude) that conflicts with an
    /// endpoint's own, or an endpoint that cannot take one.
    #[error("{on}: cannot distribute {field} into endpoint {endpoint}")]
    UnitDistributionConflict {
        /// The interval or pair.
        on: String,
        /// `unit`, `denomination`, `per_unit`, `unit_written`,
        /// `unit_denominator_amount`, `magnitude` or `magnitude_written`.
        field: String,
        /// The endpoint's type.
        endpoint: String,
    },
}

type Result<T> = std::result::Result<T, MarshalError>;

/// Wire to typed structure.
pub fn from_quark(wire: &quark::Node, strictness: Strictness) -> Result<Node> {
    let Some(spec) = schema::type_spec_by_name(&wire.type_name) else {
        return Ok(Node::new(Core::Unknown(wire.clone())));
    };
    let kind = spec.kind;
    let type_name = kind.type_name();
    let mut collected = Collected::new(kind);
    let mut extra = Vec::new();
    let mut attributes: HashMap<&str, Vec<String>> = HashMap::new();

    for member in &wire.members {
        match member {
            quark::Member::Field { name, value } => match schema::field_spec(kind, name) {
                Some(field) if field.derived => {
                    return Err(MarshalError::DerivedFieldEmitted {
                        type_name: type_name.into(),
                        field: name.clone(),
                    });
                }
                Some(field) => collected.push(field, value, strictness)?,
                None => {
                    let signature_bearing = schema::is_signature_bearing_name(name);
                    if signature_bearing || strictness == Strictness::Strict {
                        return Err(MarshalError::UnknownField {
                            type_name: type_name.into(),
                            field: name.clone(),
                            signature_bearing,
                        });
                    }
                    extra.push(member.clone());
                }
            },
            quark::Member::Attribute { name, text } => {
                let Some(attribute) = schema::attribute_spec(name) else {
                    if strictness == Strictness::Strict {
                        return Err(MarshalError::UnknownAttribute {
                            type_name: type_name.into(),
                            attribute: name.clone(),
                        });
                    }
                    extra.push(member.clone());
                    continue;
                };
                if !spec.attributes.contains(&attribute.name) {
                    if strictness == Strictness::Strict {
                        return Err(MarshalError::AttributeNotDeclaredForType {
                            type_name: type_name.into(),
                            attribute: name.clone(),
                        });
                    }
                    extra.push(member.clone());
                    continue;
                }
                let text = utf8(text, type_name, name)?;
                if matches!(
                  attribute.vocabulary,
                  Vocabulary::Closed(values) if !values.contains(&text.as_str())
                ) {
                    return Err(MarshalError::ClosedValueNotInVocabulary {
                        type_name: type_name.into(),
                        field: name.clone(),
                        value: text,
                    });
                }
                attributes.entry(attribute.name).or_default().push(text);
            }
        }
    }

    let core = build_core(kind, &mut collected)?;
    let attachments = Attachments {
        proclitics: collected.texts("proclitic"),
        proclitic_functions: collected.closed_list::<CliticFunction>("proclitic_function")?,
        enclitics: collected.texts("enclitic"),
        enclitic_functions: collected.closed_list::<CliticFunction>("enclitic_function")?,
        suffix: collected.text("suffix")?,
        suffix_function: collected.closed::<SuffixFunction>("suffix_function")?,
    };
    let realization = build_realization(&mut attributes);
    Ok(Node {
        core,
        attachments,
        realization,
        extra,
    })
}

fn utf8(bytes: &[u8], type_name: &str, field: &str) -> Result<String> {
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| MarshalError::InvalidUtf8 {
        type_name: type_name.into(),
        field: field.into(),
    })?;
    if text.contains('\0') {
        return Err(MarshalError::NulInValue {
            type_name: type_name.into(),
            field: field.into(),
        });
    }
    if text.chars().any(char::is_whitespace) {
        return Err(MarshalError::WhitespaceInValue {
            type_name: type_name.into(),
            field: field.into(),
            value: text,
        });
    }
    Ok(text)
}

/// Wire members, checked against the schema, grouped by field name.
struct Collected {
    kind: CoreKind,
    texts: HashMap<&'static str, Vec<String>>,
    nodes: HashMap<&'static str, Vec<Node>>,
}

impl Collected {
    fn new(kind: CoreKind) -> Self {
        Collected {
            kind,
            texts: HashMap::new(),
            nodes: HashMap::new(),
        }
    }

    fn type_name(&self) -> &'static str {
        self.kind.type_name()
    }

    fn push(
        &mut self,
        field: &'static schema::FieldSpec,
        value: &quark::Value,
        strictness: Strictness,
    ) -> Result<()> {
        let type_name = self.type_name();
        let seen = self.texts.get(field.name).map_or(0, Vec::len)
            + self.nodes.get(field.name).map_or(0, Vec::len);
        if field.cardinality == Cardinality::Single && seen > 0 {
            return Err(MarshalError::RepeatedSingular {
                type_name: type_name.into(),
                field: field.name.into(),
            });
        }
        match (field.value, value) {
            (ValueKind::Text(vocabulary), quark::Value::Text(bytes)) => {
                let text = utf8(bytes, type_name, field.name)?;
                if matches!(
                  vocabulary,
                  Vocabulary::Closed(values) if !values.contains(&text.as_str())
                ) {
                    return Err(MarshalError::ClosedValueNotInVocabulary {
                        type_name: type_name.into(),
                        field: field.name.into(),
                        value: text,
                    });
                }
                self.texts.entry(field.name).or_default().push(text);
            }
            (ValueKind::Node(child_kind), quark::Value::Node(child)) => {
                let child = from_quark(child, strictness)?;
                if let ChildKind::Of(expected) = child_kind
                    && child.kind() != Some(expected)
                {
                    return Err(MarshalError::WrongChildType {
                        type_name: type_name.into(),
                        field: field.name.into(),
                        expected: expected.type_name(),
                        found: child.type_name().to_string(),
                    });
                }
                self.nodes.entry(field.name).or_default().push(child);
            }
            (ValueKind::Text(_), quark::Value::Node(_)) => {
                return Err(MarshalError::WrongValueKind {
                    type_name: type_name.into(),
                    field: field.name.into(),
                    expected: "text",
                });
            }
            (ValueKind::Node(_), quark::Value::Text(_)) => {
                return Err(MarshalError::WrongValueKind {
                    type_name: type_name.into(),
                    field: field.name.into(),
                    expected: "node",
                });
            }
        }
        Ok(())
    }

    fn text(&mut self, name: &str) -> Result<Option<String>> {
        Ok(self.texts.remove(name).and_then(|mut values| values.pop()))
    }

    fn texts(&mut self, name: &str) -> Vec<String> {
        self.texts.remove(name).unwrap_or_default()
    }

    fn digits(&mut self, name: &str) -> Result<Option<Digits>> {
        Ok(self.text(name)?.map(Digits))
    }

    fn closed<T: ClosedVocabulary>(&mut self, name: &str) -> Result<Option<T>> {
        match self.text(name)? {
            Some(text) => {
                T::parse(&text)
                    .map(Some)
                    .ok_or_else(|| MarshalError::ClosedValueNotInVocabulary {
                        type_name: self.type_name().into(),
                        field: name.into(),
                        value: text,
                    })
            }
            None => Ok(None),
        }
    }

    fn closed_list<T: ClosedVocabulary>(&mut self, name: &str) -> Result<Vec<T>> {
        self.texts(name)
            .into_iter()
            .map(|text| {
                T::parse(&text).ok_or_else(|| MarshalError::ClosedValueNotInVocabulary {
                    type_name: self.type_name().into(),
                    field: name.into(),
                    value: text,
                })
            })
            .collect()
    }

    fn required_closed<T: ClosedVocabulary>(&mut self, name: &str) -> Result<T> {
        self.closed(name)?.ok_or_else(|| self.missing(name))
    }

    fn required_digits(&mut self, name: &str) -> Result<Digits> {
        self.digits(name)?.ok_or_else(|| self.missing(name))
    }

    fn unit(&mut self, name: &str) -> Result<Option<Unit>> {
        match self.text(name)? {
            Some(key) => self.parse_unit(name, key).map(Some),
            None => Ok(None),
        }
    }

    fn units(&mut self, name: &str) -> Result<Vec<Unit>> {
        self.texts(name)
            .into_iter()
            .map(|key| self.parse_unit(name, key))
            .collect()
    }

    fn parse_unit(&self, name: &str, key: String) -> Result<Unit> {
        Unit::parse(&key).ok_or_else(|| MarshalError::ClosedValueNotInVocabulary {
            type_name: self.type_name().into(),
            field: name.into(),
            value: key,
        })
    }

    /// The unit group an Interval or DistributivePair writes once.
    fn unit_group(&mut self) -> Result<UnitGroup> {
        Ok(UnitGroup {
            unit: self.unit("unit")?,
            denomination: self.closed("denomination")?,
            per_unit: self.units("per_unit")?,
            written: self.text("unit_written")?,
            denominator_amount: self.digits("unit_denominator_amount")?,
        })
    }

    fn node(&mut self, name: &str) -> Option<Box<Node>> {
        self.nodes
            .remove(name)
            .and_then(|mut values| values.pop())
            .map(Box::new)
    }

    fn required_node(&mut self, name: &str) -> Result<Box<Node>> {
        self.node(name).ok_or_else(|| self.missing(name))
    }

    fn nodes(&mut self, name: &str) -> Vec<Node> {
        self.nodes.remove(name).unwrap_or_default()
    }

    fn required_nodes(&mut self, name: &str) -> Result<Vec<Node>> {
        let nodes = self.nodes(name);
        if nodes.is_empty() {
            return Err(self.missing(name));
        }
        Ok(nodes)
    }

    fn missing(&self, name: &str) -> MarshalError {
        MarshalError::MissingField {
            type_name: self.type_name().into(),
            field: name.into(),
        }
    }
}

fn build_core(kind: CoreKind, c: &mut Collected) -> Result<Core> {
    Ok(match kind {
        CoreKind::Quantity => Core::Quantity(Quantity {
            sign: c.closed("sign")?,
            integer: c.digits("integer")?,
            decimal_tail: c.digits("decimal_tail")?,
            numerator: c.digits("numerator")?,
            denominator: c.digits("denominator")?,
            power: c.digits("power")?,
            magnitude: c.closed("magnitude")?,
            magnitude_written: c.text("magnitude_written")?,
            unit: c.unit("unit")?,
            denomination: c.closed("denomination")?,
            per_unit: c.units("per_unit")?,
            unit_written: c.text("unit_written")?,
            unit_denominator_amount: c.digits("unit_denominator_amount")?,
            approximation: c.closed("approximation")?,
            approximation_written: c.text("approximation_written")?,
            parts: c.nodes("part"),
        }),
        CoreKind::Identifier => Core::Identifier(Identifier {
            scheme: c.required_closed("scheme")?,
            separators: c.closed_list("separator")?,
            segments: c.texts("segment"),
            country_code: c.digits("country_code")?,
            extension: c.digits("extension")?,
            postal_country: c.text("postal_country")?,
            electronic_kind: c.closed("electronic_kind")?,
            protocol: c.text("protocol")?,
            username: c.text("username")?,
            hosts: c.texts("host"),
            port: c.digits("port")?,
            path: c.text("path")?,
            query: c.text("query")?,
            fragment: c.text("fragment")?,
        }),
        CoreKind::TemporalName => Core::TemporalName(TemporalName {
            written_order: c.closed("written_order")?,
            weekday: c.closed("weekday")?,
            day: c.digits("day")?,
            day_suffix_written: c.text("day_suffix_written")?,
            month: c.closed("month")?,
            year: c.digits("year")?,
            era: c.text("era")?,
            named_era: c.closed("named_era")?,
            named_era_written: c.text("named_era_written")?,
            decade: c.digits("decade")?,
            century: c.digits("century")?,
            season_second_year: c.digits("season_second_year")?,
            role: c.closed("role")?,
            part_of_period: c.closed("part_of_period")?,
            hour: c.digits("hour")?,
            minute: c.digits("minute")?,
            second: c.digits("second")?,
            meridiem: c.closed("meridiem")?,
            named_time: c.closed("named_time")?,
            day_part: c.closed("day_part")?,
            zone: c.text("zone")?,
            utc_offset: c.text("utc_offset")?,
            fiscal_period: c.closed("fiscal_period")?,
        }),
        CoreKind::SequencePosition => Core::SequencePosition(SequencePosition {
            value: c.required_digits("value")?,
            construction: c.required_closed("construction")?,
            written_form: c.required_closed("written_form")?,
            suffix_written: c.text("suffix_written")?,
            counter: c.text("counter")?,
        }),
        CoreKind::IndexVector => Core::IndexVector(IndexVector {
            scheme: c.required_closed("scheme")?,
            separator: c.required_closed("separator")?,
            components: c.texts("component"),
        }),
        CoreKind::DistributivePair => {
            let role = c.required_closed("role")?;
            let mut parts = c.nodes("part");
            let unit = c.unit_group()?;
            let magnitude = c.closed::<PowerOfTen>("magnitude")?;
            let magnitude_written = c.text("magnitude_written")?;
            distribute(
                "DistributivePair",
                &mut parts,
                &unit,
                magnitude,
                magnitude_written.as_deref(),
            )?;
            Core::DistributivePair(DistributivePair { role, parts })
        }
        CoreKind::Interval => {
            let mut endpoints = vec![*c.required_node("from")?, *c.required_node("to")?];
            let unit = c.unit_group()?;
            let magnitude = c.closed::<PowerOfTen>("magnitude")?;
            let magnitude_written = c.text("magnitude_written")?;
            distribute(
                "Interval",
                &mut endpoints,
                &unit,
                magnitude,
                magnitude_written.as_deref(),
            )?;
            let mut to = endpoints.pop().expect("two endpoints");
            let from = endpoints.pop().expect("two endpoints");
            let end_abbreviated = c.closed::<EndAbbreviated>("end_abbreviated")?.is_some();
            if end_abbreviated {
                complete_abbreviated_end(&from, &mut to);
            }
            Core::Interval(Interval {
                from: Box::new(from),
                to: Box::new(to),
                end_abbreviated,
                intro: c.text("intro")?,
                approximation: c.closed("approximation")?,
                approximation_written: c.text("approximation_written")?,
            })
        }
        CoreKind::Text => Core::Text(Text {
            words: c.text("words")?,
            written: c.text("written")?,
            expansion: c.text("expansion")?,
            expansion_class: c.closed("expansion_class")?,
            spelled: c.texts("spelled"),
            symbol: c.text("symbol")?,
            reading: c.text("reading")?,
            role: None,
        }),
        CoreKind::HeadedNumber => Core::HeadedNumber(HeadedNumber {
            heads: c.nodes("head"),
            numbers: c.nodes("number"),
            coordinators: c.nodes("coordinator"),
            head_position: c.required_closed("head_position")?,
        }),
        CoreKind::Address => Core::Address(Address {
            house_number: c.node("house_number"),
            streets: c.nodes("street"),
            unit: c.node("unit"),
            locality: c.nodes("locality"),
            region: c.node("region"),
            postal_code: c.node("postal_code"),
            country: c.node("country"),
        }),
        CoreKind::Street => Core::Street(Street {
            direction: c.node("direction"),
            name: c.required_nodes("name")?,
            kind: c.node("kind"),
        }),
        CoreKind::Citation => Core::Citation(Citation {
            volume: c.node("volume"),
            source: c.node("source"),
            book: c.node("book"),
            section_marker: c.node("section_marker"),
            section: c.node("section"),
            locator: c.node("locator"),
        }),
        CoreKind::TitledName => Core::TitledName(TitledName {
            title: c.required_node("title")?,
            name: c.required_node("name")?,
        }),
        CoreKind::Expression => Core::Expression(Expression {
            elements: c.nodes("element"),
        }),
        CoreKind::Sequence => Core::Sequence(Sequence {
            items: c.nodes("item"),
        }),
    })
}

/// Distribute the wire's shared unit group (`unit`, `denomination`,
/// `per_unit`, `unit_written`, `unit_denominator_amount`) / `magnitude` /
/// `magnitude_written` into every Quantity endpoint or part lacking one.
/// A conflicting own value, or an endpoint that is not a Quantity, is an error.
fn distribute(
    on: &str,
    endpoints: &mut [Node],
    unit_group: &UnitGroup,
    magnitude: Option<PowerOfTen>,
    magnitude_written: Option<&str>,
) -> Result<()> {
    if unit_group.is_empty() && magnitude.is_none() && magnitude_written.is_none() {
        return Ok(());
    }
    // The typed node keeps a shared field only on the endpoints, so with none
    // to carry it the field would be lost.
    if endpoints.is_empty() {
        return Err(MarshalError::MissingField {
            type_name: on.into(),
            field: "part".into(),
        });
    }
    for endpoint in endpoints.iter_mut() {
        let endpoint_type = endpoint.type_name().to_string();
        let conflict = |field: &str| MarshalError::UnitDistributionConflict {
            on: on.into(),
            field: field.into(),
            endpoint: endpoint_type.clone(),
        };
        let Core::Quantity(quantity) = &mut endpoint.core else {
            let field = unit_group.first_field().unwrap_or(if magnitude.is_some() {
                "magnitude"
            } else {
                "magnitude_written"
            });
            return Err(conflict(field));
        };
        if !merge(&mut quantity.unit, &unit_group.unit) {
            return Err(conflict("unit"));
        }
        if !merge(&mut quantity.denomination, &unit_group.denomination) {
            return Err(conflict("denomination"));
        }
        if !unit_group.per_unit.is_empty() {
            if quantity.per_unit.is_empty() {
                quantity.per_unit = unit_group.per_unit.clone();
            } else if quantity.per_unit != unit_group.per_unit {
                return Err(conflict("per_unit"));
            }
        }
        if !merge(&mut quantity.unit_written, &unit_group.written) {
            return Err(conflict("unit_written"));
        }
        if !merge(
            &mut quantity.unit_denominator_amount,
            &unit_group.denominator_amount,
        ) {
            return Err(conflict("unit_denominator_amount"));
        }
        if let Some(magnitude) = magnitude {
            match quantity.magnitude {
                None => quantity.magnitude = Some(magnitude),
                Some(own) if own == magnitude => {}
                Some(_) => return Err(conflict("magnitude")),
            }
        }
        if let Some(written) = magnitude_written {
            match &quantity.magnitude_written {
                None => quantity.magnitude_written = Some(written.to_string()),
                Some(own) if own == written => {}
                Some(_) => return Err(conflict("magnitude_written")),
            }
        }
    }
    Ok(())
}

/// Fill `own` from `shared` when it is empty; false when both are present
/// and differ.
fn merge<T: Clone + PartialEq>(own: &mut Option<T>, shared: &Option<T>) -> bool {
    match (own.as_ref(), shared) {
        (_, None) => true,
        (None, Some(value)) => {
            *own = Some(value.clone());
            true
        }
        (Some(mine), Some(value)) => mine == value,
    }
}

/// Complete an end written as a suffix of the start (`end_abbreviated`,
/// invariant R4): "1968-69" → year 1969, "pp. 112-15" →
/// integer 115, "Romans 12:1-2" → components [12, 2]. The written end's
/// digits are kept and the omitted leading digits (or IndexVector
/// components) are copied from the start. An end no shorter than the start
/// is left as written — a wire that already carries the completed end
/// re-parses unchanged — and the R4 validator judges the result; endpoints
/// with no completable field are likewise left for R4.
fn complete_abbreviated_end(from: &Node, to: &mut Node) {
    match (&from.core, &mut to.core) {
        (Core::Quantity(from), Core::Quantity(to)) => {
            complete_digits(&from.integer, &mut to.integer);
        }
        (Core::TemporalName(from), Core::TemporalName(to)) => {
            complete_digits(&from.year, &mut to.year);
        }
        (Core::IndexVector(from), Core::IndexVector(to))
            if to.components.len() < from.components.len() =>
        {
            let missing = from.components.len() - to.components.len();
            to.components
                .splice(0..0, from.components[..missing].iter().cloned());
        }
        _ => {}
    }
}

fn complete_digits(from: &Option<Digits>, to: &mut Option<Digits>) {
    if let (Some(from), Some(to)) = (from, to)
        && from.is_well_formed()
        && to.is_well_formed()
        && to.0.len() < from.0.len()
    {
        to.0 = format!("{}{}", &from.0[..from.0.len() - to.0.len()], to.0);
    }
}

fn build_realization(attributes: &mut HashMap<&str, Vec<String>>) -> Realization {
    fn hint<T: ClosedVocabulary>(
        attributes: &mut HashMap<&str, Vec<String>>,
        name: &str,
    ) -> Hint<T> {
        let values = attributes.remove(name).unwrap_or_default();
        // Values were checked against the vocabulary when collected.
        Hint::from_values(values.iter().filter_map(|text| T::parse(text)).collect())
    }
    Realization {
        grouping: hint(attributes, "grouping"),
        zero_word: hint(attributes, "zero_word"),
        gender: hint(attributes, "gender"),
        number: hint(attributes, "number"),
        case: hint(attributes, "case"),
        definiteness: hint(attributes, "definiteness"),
        agreement_provenance: hint(attributes, "agreement_provenance"),
        numeral_system: hint(attributes, "numeral_system"),
        language: Hint::from_values(attributes.remove("language").unwrap_or_default()),
        register: hint(attributes, "register"),
        article: hint(attributes, "article"),
        unit_wording: hint(attributes, "unit_wording"),
        year_reading: hint(attributes, "year_reading"),
        date_order: hint(attributes, "date_order"),
        day_form: hint(attributes, "day_form"),
        clock_style: hint(attributes, "clock_style"),
        connector: hint(attributes, "connector"),
        separator_reading: hint(attributes, "separator_reading"),
        minor_unit_style: hint(attributes, "minor_unit_style"),
        magnitude_wording: hint(attributes, "magnitude_wording"),
        position_form: hint(attributes, "position_form"),
        letter_pronunciation: hint(attributes, "letter_pronunciation"),
        unit_once: hint(attributes, "unit_once"),
        prefix_letter: hint(attributes, "prefix_letter"),
        letter_separator: hint(attributes, "letter_separator"),
        case_style: hint(attributes, "case_style"),
        decimal_mark: hint(attributes, "decimal_mark"),
    }
}

// --------------------------------------------------------------- to_quark

/// Typed structure to wire, members in schema order: the type's fields,
/// then attachments, then attributes, then `extra`. A unit (and magnitude)
/// shared by both endpoints of an Interval is factored back onto the node
/// unless `unit_once` is `Prefer(false)`; a unit and a magnitude shared by
/// every part of a DistributivePair are factored likewise. The verbalizer's spoken order is
/// applied by the pipeline, not here.
pub fn to_quark(node: &Node) -> quark::Node {
    to_quark_with(node, Factoring::SharedUnits)
}

/// Whether `to_quark` factors a unit shared by an Interval's endpoints (or a
/// pair's parts) back onto the node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Factoring {
    /// Factor as the verbalizer expects (honouring `unit_once`).
    SharedUnits,
    /// Leave every unit where the typed structure holds it. The signature
    /// uses this so that factoring, a realization choice, cannot change it.
    Never,
}

/// [`to_quark`] with explicit control over unit factoring.
pub fn to_quark_with(node: &Node, factoring: Factoring) -> quark::Node {
    let mut wire = match &node.core {
        Core::Unknown(raw) => return raw.clone(),
        core => quark::Node::new(core.type_name()),
    };
    push_core(&node.core, &node.realization, factoring, &mut wire);
    let attachments = &node.attachments;
    for proclitic in &attachments.proclitics {
        wire = wire.field("proclitic", proclitic.as_bytes());
    }
    for function in &attachments.proclitic_functions {
        wire = wire.field("proclitic_function", function.as_str());
    }
    for enclitic in &attachments.enclitics {
        wire = wire.field("enclitic", enclitic.as_bytes());
    }
    for function in &attachments.enclitic_functions {
        wire = wire.field("enclitic_function", function.as_str());
    }
    if let Some(suffix) = &attachments.suffix {
        wire = wire.field("suffix", suffix.as_bytes());
    }
    if let Some(function) = &attachments.suffix_function {
        wire = wire.field("suffix_function", function.as_str());
    }
    push_realization(&node.realization, &mut wire);
    wire.members.extend(node.extra.iter().cloned());
    wire
}

fn text(wire: &mut quark::Node, name: &str, value: &Option<impl AsRef<str>>) {
    if let Some(value) = value {
        wire.members.push(quark::Member::Field {
            name: name.into(),
            value: quark::Value::Text(value.as_ref().as_bytes().to_vec()),
        });
    }
}

fn closed<T: ClosedVocabulary>(wire: &mut quark::Node, name: &str, value: &Option<T>) {
    if let Some(value) = value {
        wire.members.push(quark::Member::Field {
            name: name.into(),
            value: quark::Value::Text(value.as_str().as_bytes().to_vec()),
        });
    }
}

fn digits(wire: &mut quark::Node, name: &str, value: &Option<Digits>) {
    text(wire, name, &value.as_ref().map(|d| d.0.as_str()));
}

fn child(wire: &mut quark::Node, name: &str, node: &Node, factoring: Factoring) {
    wire.members.push(quark::Member::Field {
        name: name.into(),
        value: quark::Value::Node(to_quark_with(node, factoring)),
    });
}

fn children(wire: &mut quark::Node, name: &str, nodes: &[Node], factoring: Factoring) {
    for node in nodes {
        child(wire, name, node, factoring);
    }
}

fn push_core(core: &Core, realization: &Realization, factoring: Factoring, wire: &mut quark::Node) {
    let f = factoring;
    match core {
        Core::Quantity(q) => push_quantity(q, f, wire),
        Core::Identifier(i) => {
            closed(wire, "scheme", &Some(i.scheme));
            for (index, segment) in i.segments.iter().enumerate() {
                if let Some(separator) = i.separators.get(index) {
                    closed(wire, "separator", &Some(*separator));
                }
                text(wire, "segment", &Some(segment));
            }
            for separator in i.separators.iter().skip(i.segments.len()) {
                closed(wire, "separator", &Some(*separator));
            }
            digits(wire, "country_code", &i.country_code);
            digits(wire, "extension", &i.extension);
            text(wire, "postal_country", &i.postal_country);
            closed(wire, "electronic_kind", &i.electronic_kind);
            text(wire, "protocol", &i.protocol);
            text(wire, "username", &i.username);
            for host in &i.hosts {
                text(wire, "host", &Some(host));
            }
            digits(wire, "port", &i.port);
            text(wire, "path", &i.path);
            text(wire, "query", &i.query);
            text(wire, "fragment", &i.fragment);
        }
        Core::TemporalName(t) => {
            closed(wire, "written_order", &t.written_order);
            closed(wire, "weekday", &t.weekday);
            digits(wire, "day", &t.day);
            text(wire, "day_suffix_written", &t.day_suffix_written);
            closed(wire, "month", &t.month);
            digits(wire, "year", &t.year);
            text(wire, "era", &t.era);
            closed(wire, "named_era", &t.named_era);
            text(wire, "named_era_written", &t.named_era_written);
            digits(wire, "decade", &t.decade);
            digits(wire, "century", &t.century);
            digits(wire, "season_second_year", &t.season_second_year);
            closed(wire, "role", &t.role);
            closed(wire, "part_of_period", &t.part_of_period);
            digits(wire, "hour", &t.hour);
            digits(wire, "minute", &t.minute);
            digits(wire, "second", &t.second);
            closed(wire, "meridiem", &t.meridiem);
            closed(wire, "named_time", &t.named_time);
            closed(wire, "day_part", &t.day_part);
            text(wire, "zone", &t.zone);
            text(wire, "utc_offset", &t.utc_offset);
            closed(wire, "fiscal_period", &t.fiscal_period);
        }
        Core::SequencePosition(s) => {
            digits(wire, "value", &Some(s.value.clone()));
            closed(wire, "construction", &Some(s.construction));
            closed(wire, "written_form", &Some(s.written_form));
            text(wire, "suffix_written", &s.suffix_written);
            text(wire, "counter", &s.counter);
        }
        Core::IndexVector(v) => {
            closed(wire, "scheme", &Some(v.scheme));
            closed(wire, "separator", &Some(v.separator));
            for component in &v.components {
                text(wire, "component", &Some(component));
            }
        }
        Core::DistributivePair(p) => {
            closed(wire, "role", &Some(p.role));
            let parts: Vec<&Node> = p.parts.iter().collect();
            let (shared, magnitude) = if f == Factoring::SharedUnits {
                (shared_unit_of(&parts), shared_magnitude(&parts))
            } else {
                (None, None)
            };
            for part in &p.parts {
                child(
                    wire,
                    "part",
                    &strip_shared(part, shared.as_ref(), magnitude.as_ref()),
                    f,
                );
            }
            if let Some(shared) = &shared {
                shared.push(wire);
            }
            if let Some((power, written)) = magnitude {
                closed(wire, "magnitude", &Some(power));
                text(wire, "magnitude_written", &written);
            }
        }
        Core::Interval(i) => {
            let endpoints = [i.from.as_ref(), i.to.as_ref()];
            let factor = f == Factoring::SharedUnits
                && !matches!(realization.unit_once, Hint::Prefer(UnitOnce::False));
            let shared = if factor {
                shared_unit_of(&endpoints)
            } else {
                None
            };
            let magnitude = if factor {
                shared_magnitude(&endpoints)
            } else {
                None
            };
            child(
                wire,
                "from",
                &strip_shared(&i.from, shared.as_ref(), magnitude.as_ref()),
                f,
            );
            child(
                wire,
                "to",
                &strip_shared(&i.to, shared.as_ref(), magnitude.as_ref()),
                f,
            );
            if i.end_abbreviated {
                closed(wire, "end_abbreviated", &Some(EndAbbreviated::True));
            }
            text(wire, "intro", &i.intro);
            closed(wire, "approximation", &i.approximation);
            text(wire, "approximation_written", &i.approximation_written);
            if let Some(shared) = &shared {
                shared.push(wire);
            }
            if let Some((power, written)) = magnitude {
                closed(wire, "magnitude", &Some(power));
                text(wire, "magnitude_written", &written);
            }
        }
        Core::Text(t) => {
            text(wire, "words", &t.words);
            text(wire, "written", &t.written);
            text(wire, "expansion", &t.expansion);
            closed(wire, "expansion_class", &t.expansion_class);
            for run in &t.spelled {
                text(wire, "spelled", &Some(run));
            }
            text(wire, "symbol", &t.symbol);
            text(wire, "reading", &t.reading);
        }
        Core::HeadedNumber(h) => {
            children(wire, "head", &h.heads, f);
            // Numbers and coordinators alternate in writing ("482 and 483");
            // emitting them interleaved keeps that order on the wire, as the
            // parallel `separator`/`segment` fields do.
            for (index, number) in h.numbers.iter().enumerate() {
                if let Some(coordinator) = index
                    .checked_sub(1)
                    .and_then(|previous| h.coordinators.get(previous))
                {
                    child(wire, "coordinator", coordinator, f);
                }
                child(wire, "number", number, f);
            }
            for coordinator in h
                .coordinators
                .iter()
                .skip(h.numbers.len().saturating_sub(1))
            {
                child(wire, "coordinator", coordinator, f);
            }
            closed(wire, "head_position", &Some(h.head_position));
        }
        Core::Address(_)
        | Core::Street(_)
        | Core::Citation(_)
        | Core::TitledName(_)
        | Core::Expression(_)
        | Core::Sequence(_) => {
            for (slot, node) in core.child_slots() {
                child(wire, slot, node, f);
            }
        }
        Core::Unknown(_) => unreachable!("handled by to_quark"),
    }
}

fn push_quantity(q: &Quantity, factoring: Factoring, wire: &mut quark::Node) {
    closed(wire, "sign", &q.sign);
    digits(wire, "integer", &q.integer);
    digits(wire, "decimal_tail", &q.decimal_tail);
    digits(wire, "numerator", &q.numerator);
    digits(wire, "denominator", &q.denominator);
    digits(wire, "power", &q.power);
    closed(wire, "magnitude", &q.magnitude);
    text(wire, "magnitude_written", &q.magnitude_written);
    UnitGroup::of(q).push(wire);
    closed(wire, "approximation", &q.approximation);
    text(wire, "approximation_written", &q.approximation_written);
    children(wire, "part", &q.parts, factoring);
}

fn quantity_of(node: &Node) -> Option<&Quantity> {
    match &node.core {
        Core::Quantity(quantity) => Some(quantity),
        _ => None,
    }
}

/// A unit with what travels with it: its denomination, its denominators,
/// its written form and the amount on its first denominator. An Interval
/// or DistributivePair writes the group once; it distributes into every
/// endpoint whole and factors back only whole.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct UnitGroup {
    unit: Option<Unit>,
    denomination: Option<Denomination>,
    per_unit: Vec<Unit>,
    written: Option<String>,
    denominator_amount: Option<Digits>,
}

impl UnitGroup {
    /// A Quantity's own group.
    fn of(q: &Quantity) -> UnitGroup {
        UnitGroup {
            unit: q.unit.clone(),
            denomination: q.denomination,
            per_unit: q.per_unit.clone(),
            written: q.unit_written.clone(),
            denominator_amount: q.unit_denominator_amount.clone(),
        }
    }

    fn is_empty(&self) -> bool {
        self.first_field().is_none()
    }

    /// The first field the group carries, in schema order.
    fn first_field(&self) -> Option<&'static str> {
        if self.unit.is_some() {
            Some("unit")
        } else if self.denomination.is_some() {
            Some("denomination")
        } else if !self.per_unit.is_empty() {
            Some("per_unit")
        } else if self.written.is_some() {
            Some("unit_written")
        } else if self.denominator_amount.is_some() {
            Some("unit_denominator_amount")
        } else {
            None
        }
    }

    /// The group's fields in schema order.
    fn push(&self, wire: &mut quark::Node) {
        text(wire, "unit", &self.unit.as_ref().map(Unit::key));
        closed(wire, "denomination", &self.denomination);
        for denominator in &self.per_unit {
            text(wire, "per_unit", &Some(denominator.key()));
        }
        text(wire, "unit_written", &self.written);
        digits(wire, "unit_denominator_amount", &self.denominator_amount);
    }
}

/// The unit group every node carries, when they all carry a unit (or,
/// for a count per a unit, `6-8/day`, a denominator alone) and the
/// identical group; a part differing in any component, a denominator
/// included, keeps the whole group on every part.
fn shared_unit_of(nodes: &[&Node]) -> Option<UnitGroup> {
    let mut groups = nodes.iter().map(|node| {
        quantity_of(node)
            .filter(|q| q.unit.is_some() || !q.per_unit.is_empty())
            .map(UnitGroup::of)
    });
    let first = groups.next().flatten()?;
    groups
        .all(|group| group.as_ref() == Some(&first))
        .then_some(first)
}

fn shared_magnitude(nodes: &[&Node]) -> Option<(PowerOfTen, Option<String>)> {
    let mut magnitudes = nodes.iter().map(|node| {
        quantity_of(node).and_then(|q| q.magnitude.map(|m| (m, q.magnitude_written.clone())))
    });
    let first = magnitudes.next().flatten()?;
    magnitudes
        .all(|m| m.as_ref() == Some(&first))
        .then_some(first)
}

fn strip_shared(
    node: &Node,
    unit: Option<&UnitGroup>,
    magnitude: Option<&(PowerOfTen, Option<String>)>,
) -> Node {
    if unit.is_none() && magnitude.is_none() {
        return node.clone();
    }
    let mut stripped = node.clone();
    if let Core::Quantity(quantity) = &mut stripped.core {
        if unit.is_some() {
            quantity.unit = None;
            quantity.denomination = None;
            quantity.per_unit.clear();
            quantity.unit_written = None;
            quantity.unit_denominator_amount = None;
        }
        if magnitude.is_some() {
            quantity.magnitude = None;
            quantity.magnitude_written = None;
        }
    }
    stripped
}

fn push_realization(r: &Realization, wire: &mut quark::Node) {
    fn hint<T: ClosedVocabulary>(wire: &mut quark::Node, name: &str, hint: &Hint<T>) {
        for value in hint.values() {
            wire.members.push(quark::Member::Attribute {
                name: name.into(),
                text: value.as_str().as_bytes().to_vec(),
            });
        }
    }
    hint(wire, "grouping", &r.grouping);
    hint(wire, "zero_word", &r.zero_word);
    hint(wire, "gender", &r.gender);
    hint(wire, "number", &r.number);
    hint(wire, "case", &r.case);
    hint(wire, "definiteness", &r.definiteness);
    hint(wire, "agreement_provenance", &r.agreement_provenance);
    hint(wire, "numeral_system", &r.numeral_system);
    for language in r.language.values() {
        wire.members.push(quark::Member::Attribute {
            name: "language".into(),
            text: language.as_bytes().to_vec(),
        });
    }
    hint(wire, "register", &r.register);
    hint(wire, "article", &r.article);
    hint(wire, "unit_wording", &r.unit_wording);
    hint(wire, "year_reading", &r.year_reading);
    hint(wire, "date_order", &r.date_order);
    hint(wire, "day_form", &r.day_form);
    hint(wire, "clock_style", &r.clock_style);
    hint(wire, "connector", &r.connector);
    hint(wire, "separator_reading", &r.separator_reading);
    hint(wire, "minor_unit_style", &r.minor_unit_style);
    hint(wire, "magnitude_wording", &r.magnitude_wording);
    hint(wire, "position_form", &r.position_form);
    hint(wire, "letter_pronunciation", &r.letter_pronunciation);
    hint(wire, "unit_once", &r.unit_once);
    hint(wire, "prefix_letter", &r.prefix_letter);
    hint(wire, "letter_separator", &r.letter_separator);
    hint(wire, "case_style", &r.case_style);
    hint(wire, "decimal_mark", &r.decimal_mark);
}

#[cfg(test)]
mod tests;
