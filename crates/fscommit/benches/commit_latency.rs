//! Times `fscommit --edit` on the benchmark message.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use criterion::Criterion;

fn binary() -> PathBuf {
    if let Ok(path) = std::env::var("FSCOMMIT_BIN") {
        return PathBuf::from(path);
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/release")
        .join(format!("fscommit{}", std::env::consts::EXE_SUFFIX))
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/fixture-commit.msg")
}

fn run_once(binary: &Path, fixture: &Path) {
    let status = Command::new(binary)
        .arg("--edit")
        .arg(fixture)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    assert!(
        status.as_ref().is_ok_and(ExitStatus::success),
        "spawn {status:?} ({})",
        binary.display()
    );
}

fn commit_latency(criterion: &mut Criterion) {
    let binary = binary();
    let fixture = fixture();
    for _ in 0..20 {
        run_once(&binary, &fixture);
    }
    criterion.bench_function("commit_latency", |bencher| {
        bencher.iter(|| run_once(&binary, &fixture));
    });
}

fn main() {
    let mut criterion = Criterion::default().configure_from_args().sample_size(200);
    commit_latency(&mut criterion);
    criterion.final_summary();
}
