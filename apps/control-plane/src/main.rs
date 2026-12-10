use std::process::ExitCode;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    // Pin one rustls provider: kube and reqwest both enable rustls, and the
    // crate features alone leave the choice ambiguous.
    let _ = rustls::crypto::ring::default_provider().install_default();

    // Resolve a Vault Transit-wrapped sealing key before the application starts.
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("failed to start the key runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    let keys = runtime.block_on(stratus_secrets::initialize());
    runtime.shutdown_background();
    if let Err(error) = keys {
        eprintln!("failed to resolve the sealing key: {error}");
        return ExitCode::FAILURE;
    }

    app::configure().run()
}
