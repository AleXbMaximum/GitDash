use std::path::{Path, PathBuf};

use builder_core::{
    normalize_process_path, BuildError, BuildResult, BuildTier as Tier, Host, Runtime,
};

pub(crate) const PROJECT_NAME: &str = "GitDash";
pub(crate) const PROJECT_ID: &str = "gitdash";
pub(crate) const VITE_PORT: u16 = 1420;
pub(crate) const BUNDLE_ID: &str = "io.github.alexbmaximum.GitDash";
pub(crate) const LEGACY_BUNDLE_ID: &str = "local.alexbmaximum.GitDash";
/// Windows keeps every packaged output inside the checkout, in the layout the macOS artifact
/// store uses, outside every build and deep cleanup target: `-c` leaves the apps in place and
/// running, and only purge removes them.
pub(crate) const WINDOWS_OUTPUT_HOME: &str = "tools/builder/out";
/// Where a supervised clean used to park Windows outputs before they moved out of the Cargo
/// target; read only to bring them home.
pub(crate) const LEGACY_RESCUE_DIRECTORY: &str = "tools/builder/.rescue";
pub(crate) const PACKAGED_TIERS: [Tier; 3] = [Tier::Dist, Tier::Max, Tier::Release];
pub(crate) const NATIVE_SCRIPT: &str = "mac/scripts/build.sh";
/// The SwiftUI app's Xcode output, a build cleanup target, and its Swift package checkouts beside
/// it, outside every target: each checkout is a Git repository, and cleanup refuses a folder that
/// holds one. Both are the Builder's own, apart from `mac/scripts/build.sh`'s defaults, so a
/// Builder build never shares Xcode's build database with a gate build running at the same time.
pub(crate) const NATIVE_DERIVED_DATA: &str = "mac/.generated/builder/DerivedData";
pub(crate) const NATIVE_SOURCE_PACKAGES: &str = "mac/.generated/builder/SourcePackages";
pub(crate) const NATIVE_BUNDLE: &str = "GitDash.app";
pub(crate) const NATIVE_EXECUTABLE: &str = "GitDash";

pub(crate) fn app_dir(runtime: &Runtime) -> PathBuf {
    runtime.path("app")
}

pub(crate) fn release_dir(runtime: &Runtime) -> PathBuf {
    runtime.path("app/src-tauri/target/release")
}

pub(crate) fn app_binary(runtime: &Runtime) -> PathBuf {
    release_dir(runtime).join(format!("GitDash{}", runtime.host().exe_suffix()))
}

pub(crate) fn release_sidecar(runtime: &Runtime) -> PathBuf {
    release_dir(runtime).join(format!("gitdash-engine{}", runtime.host().exe_suffix()))
}

pub(crate) fn tier_app_name(runtime: &Runtime, tier: Tier) -> String {
    format!(
        "GitDash-{}{}",
        tier.output_label(),
        runtime.host().exe_suffix()
    )
}

pub(crate) fn tier_sidecar_name(runtime: &Runtime) -> String {
    format!("gitdash-engine{}", runtime.host().exe_suffix())
}

pub(crate) fn engine_name(runtime: &Runtime) -> String {
    format!("gitdash{}", runtime.host().exe_suffix())
}

pub(crate) fn tier_store_relative(tier: Tier) -> PathBuf {
    PathBuf::from("tiers").join(tier.key())
}

pub(crate) fn engine_store_relative(runtime: &Runtime) -> PathBuf {
    PathBuf::from("engine").join(engine_name(runtime))
}

pub(crate) fn windows_output_path(runtime: &Runtime, relative: impl AsRef<Path>) -> PathBuf {
    runtime.path(WINDOWS_OUTPUT_HOME).join(relative)
}

pub(crate) fn tier_dir(runtime: &Runtime, tier: Tier) -> PathBuf {
    windows_output_path(runtime, tier_store_relative(tier))
}

pub(crate) fn tier_app_binary(runtime: &Runtime, tier: Tier) -> PathBuf {
    tier_dir(runtime, tier).join(tier_app_name(runtime, tier))
}

pub(crate) fn tier_sidecar(runtime: &Runtime, tier: Tier) -> PathBuf {
    tier_dir(runtime, tier).join(tier_sidecar_name(runtime))
}

pub(crate) fn engine_binary(runtime: &Runtime) -> PathBuf {
    runtime.path("core/target/release").join(engine_name(runtime))
}

pub(crate) fn windows_installer_home(runtime: &Runtime) -> PathBuf {
    windows_output_path(runtime, "installers")
}

pub(crate) fn windows_published_engine(runtime: &Runtime) -> PathBuf {
    windows_output_path(runtime, engine_store_relative(runtime))
}

/// The root a purge removes published outputs from: the checkout's output home on Windows,
/// the durable Builder artifact namespace on macOS.
pub(crate) fn published_root(runtime: &Runtime) -> BuildResult<PathBuf> {
    match runtime.host() {
        Host::Windows => Ok(runtime.path(WINDOWS_OUTPUT_HOME)),
        Host::Macos => runtime.project_artifact_root(PROJECT_ID),
    }
}

pub(crate) fn parent_directory(path: &Path) -> BuildResult<&Path> {
    path.parent()
        .ok_or_else(|| BuildError::new(format!("path has no parent directory: {}", path.display())))
}

fn cargo_target_environment(
    runtime: &Runtime,
    base: &[(String, Option<String>)],
    relative_target: &str,
) -> Vec<(String, Option<String>)> {
    let mut environment = base
        .iter()
        .filter(|(name, _)| name != "CARGO_TARGET_DIR")
        .cloned()
        .collect::<Vec<_>>();
    environment.push((
        "CARGO_TARGET_DIR".to_owned(),
        Some(runtime.path(relative_target).display().to_string()),
    ));
    environment
}

pub(crate) fn app_cargo_environment(
    runtime: &Runtime,
    base: &[(String, Option<String>)],
) -> Vec<(String, Option<String>)> {
    cargo_target_environment(runtime, base, "app/src-tauri/target")
}

pub(crate) fn core_cargo_environment(
    runtime: &Runtime,
    base: &[(String, Option<String>)],
) -> Vec<(String, Option<String>)> {
    cargo_target_environment(runtime, base, "core/target")
}

pub(crate) fn require_tauri_app_host(runtime: &Runtime) -> BuildResult<()> {
    match runtime.host() {
        Host::Windows => Ok(()),
        Host::Macos => Err(BuildError::new(
            "the Tauri app builds and runs only on Windows; on macOS use `app-self` to build and install GitDash, or `build native` to publish it",
        )),
    }
}

pub(crate) fn free_app(runtime: &Runtime) -> BuildResult<()> {
    println!();
    println!("  [Kill] Freeing GitDash + engine ...");
    let needles = [
        format!("{}/", runtime.path("app/src-tauri/target").display()),
        format!("{}/", runtime.path("core/target").display()),
        format!("{}/", runtime.path("app/node_modules").display()),
        format!("{}/", published_root(runtime)?.display()),
    ];
    if runtime.dry_run() {
        runtime.print_dry_run("stop this checkout's GitDash application processes");
        return Ok(());
    }
    let processes = runtime
        .processes_matching(&needles)?
        .into_iter()
        .filter(|process| is_gitdash_runtime_process(&process.name))
        .collect::<Vec<_>>();
    runtime.kill_processes(&processes, "this GitDash checkout")?;
    Ok(())
}

pub(crate) fn is_gitdash_runtime_process(name: &str) -> bool {
    matches!(
        name.trim_end_matches(".exe").to_ascii_lowercase().as_str(),
        "gitdash" | "gitdash-dist" | "gitdash-max" | "gitdash-release" | "gitdash-engine"
    )
}

/// Stops any process running exactly this executable and waits for its file
/// lock to clear. Returns whether a process had to be stopped, so a pack step
/// can relaunch precisely what it displaced.
pub(crate) fn free_exact_executable(
    runtime: &Runtime,
    executable: &Path,
    label: &str,
) -> BuildResult<bool> {
    let stopped = if runtime.dry_run() {
        runtime.print_dry_run(&format!("stop exact {label} process"));
        false
    } else {
        let expected = normalize_process_path(&executable.display().to_string(), runtime.host());
        let processes = runtime
            .processes()?
            .into_iter()
            .filter(|process| {
                normalize_process_path(&process.executable, runtime.host()) == expected
            })
            .collect::<Vec<_>>();
        runtime.kill_processes(&processes, label)? > 0
    };
    runtime.wait_unlocked(executable)?;
    Ok(stopped)
}

/// Frees the raw Cargo products a build is about to relink: the release app
/// binary, its engine sidecar copy, and the core engine binary. Running
/// packaged tier copies are deliberately left alive — compilation never
/// touches them, so each stays up until its own pack step replaces it.
pub(crate) fn free_release_products(runtime: &Runtime) -> BuildResult<()> {
    free_exact_executable(runtime, &app_binary(runtime), "GitDash release app")?;
    free_exact_executable(runtime, &release_sidecar(runtime), "GitDash release engine")?;
    free_exact_executable(runtime, &engine_binary(runtime), "gitdash engine")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_gitdash_runtime_process;

    #[test]
    fn automatic_process_release_is_product_only() {
        for name in [
            "GitDash.exe",
            "GitDash-Dist.exe",
            "GitDash-Max",
            "GitDash-Release",
            "gitdash-engine.exe",
        ] {
            assert!(is_gitdash_runtime_process(name));
        }
        for name in [
            "explorer.exe",
            "Code.exe",
            "node.exe",
            "cargo.exe",
            "setup.exe",
        ] {
            assert!(!is_gitdash_runtime_process(name));
        }
    }
}
