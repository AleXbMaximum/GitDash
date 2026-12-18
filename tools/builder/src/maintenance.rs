use std::fs;
use std::path::{Path, PathBuf};

use builder_core::{
    confirm_cleanup, execute_cleanup, load_cleanup_manifest, plan_cleanup, print_cleanup_plan,
    print_standard_info, verify_cleanup_plan_authorization, ArtifactSourceKind, BuildError,
    BuildResult, BuildTier as Tier, CleanLevel, CleanPlan, CleanTargetSelection, CleanupManifest,
    Host, InfoLine, Runtime,
};

use crate::project::{
    app_binary, core_cargo_environment, engine_binary, engine_name, engine_store_relative,
    free_app, is_gitdash_runtime_process, parent_directory, published_root, release_dir,
    require_tauri_app_host, tier_app_binary, tier_app_name, tier_dir, tier_sidecar,
    tier_sidecar_name, windows_installer_home, windows_output_path, windows_published_engine,
    LEGACY_RESCUE_DIRECTORY, PACKAGED_TIERS, PROJECT_ID, PROJECT_NAME, VITE_PORT,
    WINDOWS_OUTPUT_HOME,
};

fn cleanup_manifest(runtime: &Runtime) -> BuildResult<CleanupManifest> {
    let manifest = load_cleanup_manifest(runtime.root())?;
    if manifest.project() != PROJECT_ID {
        return Err(BuildError::new(format!(
            "cleanup manifest project {:?} does not match {PROJECT_ID:?}",
            manifest.project()
        )));
    }
    Ok(manifest)
}

pub(crate) fn test_engine(runtime: &Runtime) -> BuildResult<()> {
    runtime.require_program("cargo")?;
    runtime.require_program("git")?;
    runtime.total(|| {
        runtime.phase("TEST - cargo test, core/", || {
            runtime.run(
                "cargo",
                ["test", "--manifest-path", "core/Cargo.toml"],
                runtime.root(),
                &core_cargo_environment(runtime, &[]),
            )
        })?;
        println!();
        println!("  ===== TESTS PASSED =====");
        Ok(())
    })
}

pub(crate) fn run_tier(runtime: &Runtime, value: &str) -> BuildResult<()> {
    require_tauri_app_host(runtime)?;
    let binary = if value.eq_ignore_ascii_case("dev") {
        runtime.path("app/src-tauri/target/debug/GitDash.exe")
    } else {
        tier_app_binary(runtime, Tier::parse(value)?)
    };
    free_app(runtime)?;
    runtime.launch(&binary)
}

pub(crate) fn kill_only(runtime: &Runtime) -> BuildResult<()> {
    free_app(runtime)?;
    match runtime.host() {
        Host::Windows => runtime.kill_port(VITE_PORT),
        Host::Macos => Ok(()),
    }
}

pub(crate) fn kill_and_unlock(runtime: &Runtime) -> BuildResult<()> {
    kill_only(runtime)?;
    match runtime.host() {
        Host::Windows => {
            runtime.wait_unlocked(&app_binary(runtime))?;
            runtime.wait_unlocked(&runtime.path("app/src-tauri/target/debug/GitDash.exe"))?;
            runtime.wait_unlocked(&engine_binary(runtime))?;
            runtime.wait_unlocked(&windows_published_engine(runtime))?;
            for tier in PACKAGED_TIERS {
                runtime.wait_unlocked(&tier_app_binary(runtime, tier))?;
                runtime.wait_unlocked(&tier_sidecar(runtime, tier))?;
            }
            Ok(())
        }
        Host::Macos => {
            runtime.kill_installed_app(Path::new("/Applications/GitDash.app"))?;
            let removed = runtime.purge_appledouble()?;
            println!("  Removed {removed} AppleDouble files.");
            Ok(())
        }
    }
}

pub(crate) fn clean(runtime: &Runtime, level: CleanLevel) -> BuildResult<()> {
    let manifest = cleanup_manifest(runtime)?;
    let plan = plan_cleanup(runtime, &manifest, level, CleanTargetSelection::Project)?;
    print_cleanup_plan(&plan);
    verify_cleanup_plan_authorization(&plan)?;
    if !plan.has_ready_targets() {
        execute_cleanup(runtime, &plan)?.require_success()?;
        return runtime.mark_cleanup_succeeded();
    }
    require_cleanup_preconditions(runtime, level)?;
    require_cleanup_process_safety(runtime, &plan, true)?;
    if !confirm_cleanup(runtime, &plan)? {
        println!("  Clean cancelled; no outputs were removed.");
        return Ok(());
    }

    require_cleanup_preconditions(runtime, level)?;
    require_cleanup_process_safety(runtime, &plan, true)?;
    release_cleanup_processes(runtime, level)?;
    if level != CleanLevel::Purge {
        adopt_legacy_artifacts(runtime)?;
    }
    require_cleanup_preconditions(runtime, level)?;
    release_cleanup_processes(runtime, level)?;
    require_cleanup_process_safety(runtime, &plan, false)?;
    execute_cleanup(runtime, &plan)?.require_success()?;
    if runtime.dry_run() {
        println!("  Cleanup dry run complete; published artifacts are preserved below Purge.");
    } else {
        println!("  Clean complete; published artifacts were preserved below Purge.");
    }
    runtime.mark_cleanup_succeeded()
}

fn require_cleanup_process_safety(
    runtime: &Runtime,
    plan: &CleanPlan,
    allow_product_processes: bool,
) -> BuildResult<()> {
    let needles = plan
        .targets
        .iter()
        .filter(|target| target.present)
        .map(|target| {
            if target.path.is_dir() {
                format!("{}/", target.path.display())
            } else {
                target.path.display().to_string()
            }
        })
        .collect::<Vec<_>>();
    if needles.is_empty() {
        return Ok(());
    }
    if runtime.dry_run() {
        runtime.print_dry_run(if allow_product_processes {
            "block unknown processes in GitDash cleanup targets; allow exact product processes until scoped release"
        } else {
            "verify no process remains in GitDash cleanup targets"
        });
        return Ok(());
    }
    let blockers = runtime
        .processes_matching(&needles)?
        .into_iter()
        .filter(|process| !allow_product_processes || !is_gitdash_runtime_process(&process.name))
        .collect::<Vec<_>>();
    if blockers.is_empty() {
        return Ok(());
    }
    let detail = blockers
        .iter()
        .map(|process| format!("{} (PID {})", process.name, process.pid))
        .collect::<Vec<_>>()
        .join(", ");
    Err(BuildError::new(format!(
        "GitDash cleanup target is used by a non-product or still-running process: {detail}; stop it and retry"
    )))
}

/// Before the output home moved out of the Cargo target, Windows outputs lived in
/// `app/src-tauri/target/builder-{tiers,installers}/`, and a supervised clean parked them in
/// the rescue directory. Brings any found there into the output home; a copy already in the
/// home was built later and wins. The old target homes are only copied from, since a running
/// tier holds its file there and the next clean removes them; parked copies are moved.
pub(crate) fn adopt_legacy_windows_outputs(runtime: &Runtime) -> BuildResult<()> {
    if runtime.host() != Host::Windows {
        return Ok(());
    }
    let parked = runtime.path(LEGACY_RESCUE_DIRECTORY);
    let old_target = runtime.path("app/src-tauri/target");
    let mut moves = Vec::new();
    for tier in PACKAGED_TIERS {
        let home = tier_dir(runtime, tier);
        for name in [tier_app_name(runtime, tier), tier_sidecar_name(runtime)] {
            let parked_tier = parked.join("tiers").join(tier.key());
            let old_tier = old_target.join("builder-tiers").join(tier.key());
            moves.push((parked_tier.join(&name), home.join(&name), true));
            moves.push((old_tier.join(&name), home.join(&name), false));
        }
    }
    moves.push((
        parked.join("engine").join(engine_name(runtime)),
        windows_published_engine(runtime),
        true,
    ));
    let installers = windows_installer_home(runtime);
    for (root, move_source) in [
        (parked.join("installers"), true),
        (old_target.join("builder-installers"), false),
    ] {
        for setup in direct_entries_with_suffix(&root, ".exe", false)? {
            let name = direct_file_name(&setup, "legacy installer")?;
            moves.push((setup, installers.join(name), move_source));
        }
    }
    moves.retain(|(source, destination, move_source)| {
        source.is_file() && (*move_source || !destination.exists())
    });
    if moves.is_empty() && !parked.exists() {
        return Ok(());
    }
    if runtime.dry_run() {
        runtime.print_dry_run(&format!(
            "move legacy Windows outputs into {}",
            runtime.path(WINDOWS_OUTPUT_HOME).display()
        ));
        return Ok(());
    }
    for (source, destination, move_source) in moves {
        if !destination.exists() {
            runtime.create_directory(parent_directory(&destination)?)?;
            runtime.copy_file(&source, &destination)?;
            println!("  [Adopt] kept {}", destination.display());
        }
        if move_source {
            runtime.remove_file(&source)?;
        }
    }
    if !parked.exists() {
        return Ok(());
    }
    require_empty_rescue_root(&parked)?;
    runtime.remove_directory(&parked)
}

fn require_empty_rescue_root(root: &Path) -> BuildResult<()> {
    let mut remaining = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).map_err(|error| {
            BuildError::new(format!("failed to read {}: {error}", directory.display()))
        })? {
            let path = entry
                .map_err(|error| {
                    BuildError::new(format!("failed to read {}: {error}", directory.display()))
                })?
                .path();
            if path.is_dir() {
                pending.push(path);
            } else {
                remaining.push(path.display().to_string());
            }
        }
    }
    if remaining.is_empty() {
        return Ok(());
    }
    Err(BuildError::new(format!(
        "unrecognized files remain in the Builder rescue directory: {}",
        remaining.join(", ")
    )))
}

fn adopt_legacy_artifacts(runtime: &Runtime) -> BuildResult<()> {
    let engine = engine_binary(runtime);
    match runtime.host() {
        Host::Windows => {
            // A published engine already in the output home is the kept one.
            let published = windows_published_engine(runtime);
            if engine.is_file() && !published.exists() {
                runtime.create_directory(parent_directory(&published)?)?;
                runtime.copy_file(&engine, &published)?;
                if !runtime.dry_run() {
                    println!("  [Adopt] kept engine {}", published.display());
                }
            }
            // A same-name setup already in the installer home is the kept one.
            let home = windows_installer_home(runtime);
            let nsis = release_dir(runtime).join("bundle/nsis");
            for setup in direct_entries_with_suffix(&nsis, ".exe", false)? {
                let name = direct_file_name(&setup, "installer")?;
                let destination = home.join(name);
                if destination.is_file() {
                    continue;
                }
                runtime.create_directory(&home)?;
                runtime.copy_file(&setup, &destination)?;
                if !runtime.dry_run() {
                    println!("  [Adopt] kept installer {}", destination.display());
                }
            }
        }
        Host::Macos => {
            if engine.is_file() {
                runtime.adopt_artifact_file(PROJECT_ID, &engine, engine_store_relative(runtime))?;
            }
        }
    }
    Ok(())
}

fn direct_file_name(path: &Path, label: &str) -> BuildResult<PathBuf> {
    path.file_name()
        .map(PathBuf::from)
        .ok_or_else(|| BuildError::new(format!("{label} has no file name: {}", path.display())))
}

fn direct_entries_with_suffix(
    directory: &Path,
    suffix: &str,
    expect_directory: bool,
) -> BuildResult<Vec<PathBuf>> {
    let container = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(BuildError::new(format!(
                "failed to inspect artifact container {}: {error}",
                directory.display()
            )))
        }
    };
    if !container.is_dir() || metadata_is_link_or_reparse(&container) {
        return Err(BuildError::new(format!(
            "artifact container is not a real directory: {}",
            directory.display()
        )));
    }
    let mut matches = Vec::new();
    for entry in fs::read_dir(directory).map_err(|error| {
        BuildError::new(format!("failed to read {}: {error}", directory.display()))
    })? {
        let entry = entry.map_err(|error| {
            BuildError::new(format!(
                "failed to read {} entry: {error}",
                directory.display()
            ))
        })?;
        let path = entry.path();
        let matches_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(suffix));
        let metadata = fs::symlink_metadata(&path).map_err(|error| {
            BuildError::new(format!("failed to inspect {}: {error}", path.display()))
        })?;
        if matches_name {
            let expected = if expect_directory {
                ArtifactSourceKind::Directory
            } else {
                ArtifactSourceKind::File
            };
            if metadata_is_link_or_reparse(&metadata) || !metadata_matches_kind(&metadata, expected)
            {
                return Err(BuildError::new(format!(
                    "artifact candidate must be a real {:?}: {}",
                    expected,
                    path.display()
                )));
            }
            matches.push(path);
        }
    }
    matches.sort();
    Ok(matches)
}

fn metadata_matches_kind(metadata: &fs::Metadata, kind: ArtifactSourceKind) -> bool {
    match kind {
        ArtifactSourceKind::File => metadata.is_file(),
        ArtifactSourceKind::Directory => metadata.is_dir(),
    }
}

#[cfg(windows)]
fn metadata_is_link_or_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_type().is_symlink()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn metadata_is_link_or_reparse(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn release_cleanup_processes(runtime: &Runtime, level: CleanLevel) -> BuildResult<()> {
    let mut owned_roots = vec![
        format!("{}/", runtime.path("app/src-tauri/target").display()),
        format!("{}/", runtime.path("core/target").display()),
        format!("{}/", runtime.path("app/node_modules").display()),
    ];
    if level == CleanLevel::Purge {
        owned_roots.push(format!("{}/", published_root(runtime)?.display()));
    }
    if runtime.dry_run() {
        runtime.print_dry_run("stop scoped GitDash cache/artifact GUI processes");
        return Ok(());
    }
    let processes = runtime
        .processes_matching(&owned_roots)?
        .into_iter()
        .filter(|process| is_gitdash_runtime_process(&process.name))
        .collect::<Vec<_>>();
    runtime
        .kill_processes(&processes, "GitDash cleanup targets")
        .map(|_| ())
}

pub(crate) fn require_installer_processes_stopped(runtime: &Runtime) -> BuildResult<()> {
    require_installer_processes_stopped_in(runtime, true)
}

fn require_cleanup_preconditions(runtime: &Runtime, level: CleanLevel) -> BuildResult<()> {
    require_installer_processes_stopped_in(runtime, level == CleanLevel::Purge)?;
    if runtime.host() == Host::Macos && level == CleanLevel::Purge {
        runtime.require_disk_images_unmounted(&[runtime.project_artifact_root(PROJECT_ID)?])?;
    }
    Ok(())
}

fn require_installer_processes_stopped_in(
    runtime: &Runtime,
    include_published_artifacts: bool,
) -> BuildResult<()> {
    if runtime.dry_run() {
        runtime.print_dry_run("verify scoped GitDash installer processes are stopped");
        return Ok(());
    }
    let mut roots = vec![format!(
        "{}/",
        release_dir(runtime).join("bundle").display()
    )];
    if include_published_artifacts {
        roots.push(format!("{}/", published_root(runtime)?.display()));
    }
    let blockers = runtime
        .processes_matching(&roots)?
        .into_iter()
        .filter(|process| {
            let name = process.name.trim_end_matches(".exe").to_ascii_lowercase();
            name.contains("setup") || name.contains("installer")
        })
        .collect::<Vec<_>>();
    if blockers.is_empty() {
        return Ok(());
    }
    let detail = blockers
        .iter()
        .map(|process| format!("{} (PID {})", process.name, process.pid))
        .collect::<Vec<_>>()
        .join(", ");
    Err(BuildError::new(format!(
        "GitDash operation is blocked by scoped installer process(es): {detail}; stop them and retry"
    )))
}

pub(crate) fn reveal(runtime: &Runtime) -> BuildResult<()> {
    match runtime.host() {
        Host::Windows => {
            let installers = windows_installer_home(runtime);
            let tiers = windows_output_path(runtime, "tiers");
            let target = if installers.is_dir() {
                installers
            } else if tiers.is_dir() {
                tiers
            } else {
                runtime.root().to_path_buf()
            };
            runtime.reveal(&target)
        }
        Host::Macos => runtime.reveal(&runtime.project_artifact_root(PROJECT_ID)?),
    }
}

pub(crate) fn info(runtime: &Runtime) -> BuildResult<()> {
    let extra = [
        InfoLine {
            suffix: "dev | build <tier>|installer | run",
            detail: "Windows only: the Tauri app",
        },
        InfoLine {
            suffix: "build engine",
            detail: "build only the standalone Rust engine",
        },
        InfoLine {
            suffix: "build native",
            detail: "macOS: build and publish the SwiftUI app",
        },
        InfoLine {
            suffix: "test",
            detail: "run the engine Cargo tests",
        },
        InfoLine {
            suffix: "app-self",
            detail: "macOS: build, verify, and install the SwiftUI app",
        },
        InfoLine {
            suffix: "clean [build|deep|purge]",
            detail: "caches; + downloads; + published artifacts",
        },
    ];
    print_standard_info(runtime, PROJECT_NAME, &extra);
    Ok(())
}

pub(crate) fn doctor(runtime: &Runtime) -> BuildResult<()> {
    runtime.doctor_header(PROJECT_NAME);
    runtime.assert_file("app/package.json", "frontend package")?;
    runtime.assert_file("app/src-tauri/Cargo.toml", "Tauri manifest")?;
    runtime.assert_file("app/scripts/build-engine.mjs", "engine build script")?;
    runtime.assert_file("core/Cargo.toml", "engine manifest")?;
    cleanup_manifest(runtime)?;
    println!(
        "  [ok] cleanup manifest: {}",
        runtime.path("tools/builder/cleanup.toml").display()
    );
    println!(
        "  [ok] cargo: {}",
        runtime.require_program("cargo")?.display()
    );
    println!(
        "  [ok] node:  {}",
        runtime.require_program("node")?.display()
    );
    println!(
        "  [ok] npm:   {}",
        runtime.require_program("npm")?.display()
    );
    if runtime.host() == Host::Windows {
        println!(
            "  [ok] npx:   {}",
            runtime.require_program("npx")?.display()
        );
    }
    println!(
        "  [ok] git:   {}",
        runtime.require_program("git")?.display()
    );
    println!("GitDash builder doctor passed.");
    Ok(())
}

pub(crate) fn print_help() {
    println!(
        "GitDash builder\n\n\
         Commands:\n\
           dev\n\
           build dist|max|release|12|13|23|123|installer\n\
           build engine\n\
           build native                   publish the SwiftUI app, macOS only\n\
           test\n\
           run dev|dist|max|release\n\
           kill | unlock | clean [build|deep|purge] | doctor | info\n\
           app-self                       install the SwiftUI app, macOS only\n\
           reveal\n\n\
         Windows only (the Tauri app): dev, build <tier>|installer, run\n\n\
         Global flags:\n\
           --dry-run\n\
           --yes                            confirm a cleanup plan without prompting\n\
           --host windows|macos           with --dry-run only"
    );
}
