//! Running the graph: the execution provider and load options of a
//! session, the [`Inference`] backend the span scorer runs its spans on, and one
//! ONNX Runtime session as that backend ([`SessionInference`]).

use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::SpanScorerError;
use super::collate::{Collated, PaddedShape, collate_padded, run_collated};
use super::features::{SentenceEncoding, SpanFeatures};

static ENVIRONMENT: OnceLock<ort::environment::Environment> = OnceLock::new();
static ENVIRONMENT_INIT: Mutex<()> = Mutex::new(());

/// Returns the process's shared ONNX Runtime environment, initializing it on
/// first use with telemetry disabled. `ort` allows only one environment per
/// process and keeps `OrtEnv` alive while this handle lives.
fn environment() -> Result<&'static ort::environment::Environment, SpanScorerError> {
    if let Some(env) = ENVIRONMENT.get() {
        return Ok(env);
    }
    let _guard = ENVIRONMENT_INIT
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(env) = ENVIRONMENT.get() {
        return Ok(env);
    }
    #[cfg(feature = "ort-load-dynamic")]
    let builder = {
        let path = match std::env::var_os("ORT_DYLIB_PATH") {
            Some(path) if !path.is_empty() => std::path::PathBuf::from(path),
            _ => std::path::PathBuf::from(format!(
                "{}onnxruntime{}",
                std::env::consts::DLL_PREFIX,
                std::env::consts::DLL_SUFFIX
            )),
        };
        ort::init_from(&path).map_err(SpanScorerError::onnx_runtime)?
    };
    #[cfg(not(feature = "ort-load-dynamic"))]
    let builder = ort::init();
    let env = builder
        .with_telemetry(false)
        .build()
        .map_err(SpanScorerError::onnx_runtime)?;
    Ok(ENVIRONMENT.get_or_init(|| env))
}

/// Where the span scorer runs its graph, by name ([`Self::name`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Execution {
    /// The CPU execution provider only.
    #[default]
    Cpu,
    /// CUDA (TF32 off), falling back to the CPU when CUDA cannot be
    /// registered or its sessions cannot be opened.
    CudaThenCpu,
    /// CUDA in exact float32; failing to register it fails the load.
    Cuda,
}

impl Execution {
    /// Every execution provider supported by this crate.
    pub const ALL: [Execution; 3] = [Execution::Cpu, Execution::CudaThenCpu, Execution::Cuda];

    /// The name: `cpu`, `cuda_then_cpu`, `cuda`.
    pub fn name(self) -> &'static str {
        match self {
            Execution::Cpu => "cpu",
            Execution::CudaThenCpu => "cuda_then_cpu",
            Execution::Cuda => "cuda",
        }
    }
}

impl std::fmt::Display for Execution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::str::FromStr for Execution {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Execution::ALL
            .into_iter()
            .find(|execution| execution.name() == name)
            .ok_or_else(|| {
                let names: Vec<&str> = Execution::ALL.map(Execution::name).to_vec();
                format!("{name:?} is none of {}", names.join(", "))
            })
    }
}

/// Load options for [`super::OnnxScorer::load`].
#[derive(Debug, Clone)]
pub struct LoadOptions {
    /// Where the graph runs.
    pub execution: Execution,
    /// The deference threshold; `None` takes the export's
    /// (`deference.recommended_threshold.tau` in `io.json`).
    pub tau: Option<f64>,
    /// Threads ONNX Runtime may use inside one operator; `None` takes ONNX
    /// Runtime's default, one per physical core.
    pub intra_op_threads: Option<usize>,
    /// The n best the grammar lists, whose [`super::label_capacity`] the session
    /// takes for one span where the export declares none.
    pub n_best: usize,
}

impl Default for LoadOptions {
    fn default() -> Self {
        LoadOptions {
            execution: Execution::default(),
            tau: None,
            intra_op_threads: None,
            n_best: crate::backend::NBestConfig::default().n,
        }
    }
}

/// One sentence's scorable spans, owned, as an inference backend receives
/// them.
#[derive(Debug, Clone)]
pub struct SpanBatch {
    /// The tokenized sentence.
    pub sentence: SentenceEncoding,
    /// Its scorable spans, in order.
    pub spans: Vec<SpanFeatures>,
}

/// The graph an inference backend runs: the export's `span_scorer.onnx`
/// and the tokenizer's pad id.
#[derive(Debug, Clone, Copy)]
pub struct GraphSource<'a> {
    /// The ONNX graph.
    pub graph: &'a Path,
    /// The pad token id, for padding sentences to one length.
    pub pad_id: i64,
    /// The most labels one span carries ([`Inference::label_capacity`]): the
    /// export's, else [`super::label_capacity`] of the span scorer's search.
    pub labels: usize,
}

/// Runs the graph for the span scorer. The span scorer featurizes and decides;
/// a backend only turns sentences' spans into logits, and may run several
/// callers' sentences together.
pub trait Inference: Send + Sync {
    /// Per sentence of `batches`, in order, per span, its logits over the
    /// span's own labels.
    fn infer(&self, batches: Vec<SpanBatch>) -> Result<Vec<Vec<Vec<f32>>>, SpanScorerError>;

    /// The most labels one span may carry into [`Inference::infer`], the
    /// label axis the backend's sessions were built for
    /// ([`GraphSource::labels`]). The span scorer holds every span to it
    /// ([`super::featurize_span`]).
    fn label_capacity(&self) -> usize;
}

/// Run `batches` as one collated batch on `session`: per sentence, per
/// span, its logits.
pub(crate) fn run_batches(
    session: &mut ort::session::Session,
    batches: &[SpanBatch],
    pad_id: i64,
) -> Result<Vec<Vec<Vec<f32>>>, SpanScorerError> {
    run_batches_padded(session, batches, pad_id, PaddedShape::default())
}

/// [`run_batches`] with the batch padded to at least `shape`.
pub(crate) fn run_batches_padded(
    session: &mut ort::session::Session,
    batches: &[SpanBatch],
    pad_id: i64,
    shape: PaddedShape,
) -> Result<Vec<Vec<Vec<f32>>>, SpanScorerError> {
    let collated = collate_batches(batches, pad_id, shape);
    Ok(logits_by_batch(batches, run_collated(session, &collated)?))
}

/// Collate `batches` as one batch of at least `shape`.
pub fn collate_batches(batches: &[SpanBatch], pad_id: i64, shape: PaddedShape) -> Collated {
    collate_padded(
        &batches
            .iter()
            .map(|batch| (&batch.sentence, batch.spans.iter().collect()))
            .collect::<Vec<_>>(),
        pad_id,
        shape,
    )
}

/// Per sentence of `batches`, per span, its logits, from the logits of
/// every span of the collated batch in order.
pub fn logits_by_batch(batches: &[SpanBatch], span_logits: Vec<Vec<f32>>) -> Vec<Vec<Vec<f32>>> {
    let mut logits = span_logits.into_iter();
    batches
        .iter()
        .map(|batch| logits.by_ref().take(batch.spans.len()).collect())
        .collect()
}

/// One ONNX Runtime session behind a mutex: callers run one at a time,
/// each its own sentences.
pub struct SessionInference {
    pub(super) session: Mutex<ort::session::Session>,
    pad_id: i64,
    label_capacity: usize,
}

impl SessionInference {
    /// Open the graph with the execution provider and threads `options`
    /// asks for. Under [`Execution::CudaThenCpu`], a CUDA session that
    /// cannot be opened is opened again on the CPU alone.
    ///
    /// Lazily initializes a process-global ONNX Runtime `Environment` with
    /// telemetry disabled. Because ONNX Runtime permits only one environment
    /// per process, hosts managing their own `ort::Environment` should pass a
    /// custom [`Inference`] backend to [`super::OnnxScorer::load_with`]. When
    /// built with the `ort-load-dynamic` feature, the dynamically loaded
    /// `libonnxruntime` must be version `1.24.0+` (`api-24`).
    pub fn load(source: &GraphSource<'_>, options: &LoadOptions) -> Result<Self, SpanScorerError> {
        #[cfg(not(feature = "cuda"))]
        if options.execution == Execution::Cuda {
            return Err(SpanScorerError::Inference(
                "CUDA execution requires rebuilding with the `cuda` feature".to_string(),
            ));
        }

        let env = environment()?;
        let cpu = || vec![ort::ep::CPU::default().build()];
        let open = |providers: Vec<ort::ep::ExecutionProviderDispatch>| {
            let mut builder = ort::session::Session::builder(env)
                .map_err(SpanScorerError::onnx_runtime)?
                .with_execution_providers(providers)
                .map_err(SpanScorerError::onnx_runtime)?;
            if let Some(threads) = options.intra_op_threads {
                builder = builder
                    .with_intra_threads(threads)
                    .map_err(SpanScorerError::onnx_runtime)?;
            }
            builder
                .commit_from_file(source.graph)
                .map_err(SpanScorerError::onnx_runtime)
        };
        #[cfg(feature = "cuda")]
        let cuda = || ort::ep::CUDA::default().with_tf32(false).build();
        let session = match options.execution {
            Execution::Cpu => open(cpu())?,
            Execution::CudaThenCpu => {
                #[cfg(feature = "cuda")]
                {
                    match open([vec![cuda()], cpu()].concat()) {
                        Ok(session) => session,
                        Err(error) => {
                            tracing::warn!(
                              %error,
                              "the span scorer's CUDA session cannot open; running it on \
                               the CPU"
                            );
                            open(cpu())?
                        }
                    }
                }
                #[cfg(not(feature = "cuda"))]
                {
                    tracing::warn!(
                        "the span scorer was built without the `cuda` feature; running \
             it on the CPU"
                    );
                    open(cpu())?
                }
            }
            Execution::Cuda => {
                #[cfg(feature = "cuda")]
                {
                    open([vec![cuda().error_on_failure()], cpu()].concat())?
                }
                #[cfg(not(feature = "cuda"))]
                {
                    unreachable!("Execution::Cuda returned an error before opening ORT")
                }
            }
        };

        Ok(SessionInference {
            session: Mutex::new(session),
            pad_id: source.pad_id,
            label_capacity: source.labels,
        })
    }
}

impl Inference for SessionInference {
    fn infer(&self, batches: Vec<SpanBatch>) -> Result<Vec<Vec<Vec<f32>>>, SpanScorerError> {
        // A run that panicked leaves no state in the session a later run
        // reads, so the session stays usable.
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        run_batches(&mut session, &batches, self.pad_id)
    }

    fn label_capacity(&self) -> usize {
        self.label_capacity
    }
}
