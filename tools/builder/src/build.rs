use std::path::{Path, PathBuf};
use std::time::Duration;

use builder_core::{format_duration, BuildError, BuildResult, BuildTier as Tier, Host, Runtime};

use crate::maintenance::require_installer_processes_stopped;
use crate::project::{
    app_binary, app_cargo_environment, app_dir, core_cargo_environment, engine_binary,
    engine_store_relative, free_app, free_exact_executable, free_release_products,
    parent_directory, release_dir, release_sidecar, require_tauri_app_host, tier_app_binary,
    tier_app_name, tier_dir, tier_sidecar, tier_sidecar_name, windows_installer_home,
    windows_published_engine, BUNDLE_ID, LEGACY_BUNDLE_ID, NATIVE_BUNDLE, NATIVE_DERIVED_DATA,
    NATIVE_EXECUTABLE, NATIVE_SCRIPT, NATIVE_SOURCE_PACKAGES, PROJECT_ID, VITE_PORT,
};

pub(crate) fn dev(runtime: &Runtime) -> BuildResult<()> {
    require_tauri_app_host(runtime)?;
    runtime.ensure_node_modules(&app_dir(runtime))?;
    free_app(runtime)?;
    runtime.kill_port(VITE_PORT)?;
    println!();
    println!("  [Dev] engine + Vite + Tauri");
    runtime.run(
        "npm",
        ["run", "engine"],
        &app_dir(runtime),
        &core_cargo_environment(runtime, &[]),
    )?;
    runtime.run(
        "npx",
        ["tauri", "dev"],
        &app_dir(runtime),
        &app_cargo_environment(runtime, &[]),
    )
}

/// Builds never take an upfront kill: a running packaged copy stays alive
/// through compilation and is displaced only by its own pack step, which
/// relaunches it as soon as the new copy is in place.
pub(crate) fn tiers(runtime: &Runtime, tiers: &[Tier]) -> BuildResult<()> {
    require_tauri_app_host(runtime)?;
    if tiers.is_empty() {
        return Err(BuildError::new("at least one build tier is required"));
    }
    runtime.ensure_node_modules(&app_dir(runtime))?;
    free_release_products(runtime)?;
    runtime.total(|| {
        let step_count = tiers.len() * 2;
        let mut results: Vec<(Tier, Duration, u64)> = Vec::new();
        for (index, tier) in tiers.iter().copied().enumerate() {
            let release_environment = tier.release_environment(runtime.host());
            let engine_environment = core_cargo_environment(runtime, &release_environment);
            let app_environment = app_cargo_environment(runtime, &release_environment);
            let start = std::time::Instant::now();
            runtime.phase(
                &format!(
                    "[{}/{}] {} ENGINE - cargo release",
                    index * 2 + 1,
                    step_count,
                    tier.output_label().to_ascii_uppercase()
                ),
                || {
                    runtime.run(
                        "npm",
                        ["run", "engine"],
                        &app_dir(runtime),
                        &engine_environment,
                    )
                },
            )?;
            runtime.phase(
                &format!(
                    "[{}/{}] {} APP - Vite + Tauri",
                    index * 2 + 2,
                    step_count,
                    tier.output_label().to_ascii_uppercase()
                ),
                || {
                    runtime.run(
                        "npx",
                        ["tauri", "build", "--no-bundle"],
                        &app_dir(runtime),
                        &app_environment,
                    )
                },
            )?;
            let (size_mb, displaced) = pack_tier(runtime, tier)?;
            if displaced {
                runtime.launch(&tier_app_binary(runtime, tier))?;
            }
            results.push((tier, start.elapsed(), size_mb));
        }

        println!();
        println!("  ===== SELECTED TIERS BUILT OK =====");
        for (tier, elapsed, size_mb) in results {
            println!(
                "  {:<9} {}  {} MB",
                tier.output_label(),
                format_duration(elapsed),
                size_mb
            );
        }
        Ok(())
    })
}

/// Packs the built app and its engine sidecar into the tier's published
/// directory. Returns the packed size and whether a running instance of that
/// tier's app had to be stopped for the overwrite — the caller relaunches it
/// once the pack is complete. Stopping the app also takes down its sidecar
/// child; a stray standalone sidecar is stopped by its own exact path.
fn pack_tier(runtime: &Runtime, tier: Tier) -> BuildResult<(u64, bool)> {
    let displaced = free_exact_executable(
        runtime,
        &tier_app_binary(runtime, tier),
        &format!("GitDash {} tier", tier.output_label()),
    )?;
    free_exact_executable(
        runtime,
        &tier_sidecar(runtime, tier),
        &format!("GitDash {} engine", tier.output_label()),
    )?;
    let destination = tier_dir(runtime, tier);
    runtime.create_directory(&destination)?;
    let app = destination.join(tier_app_name(runtime, tier));
    runtime.copy_file(&app_binary(runtime), &app)?;
    runtime.copy_file(
        &release_sidecar(runtime),
        &destination.join(tier_sidecar_name(runtime)),
    )?;
    let size_mb = runtime.file_size_mb(&app)?;
    runtime.print_artifact(&app, &format!("PACKAGED - GitDash {}", tier.output_label()))?;
    Ok((size_mb, displaced))
}

pub(crate) fn installer(runtime: &Runtime) -> BuildResult<()> {
    require_tauri_app_host(runtime)?;
    runtime.ensure_node_modules(&app_dir(runtime))?;
    require_installer_processes_stopped(runtime)?;
    // The installer relinks only the release Cargo products; running packaged
    // tier copies never block it and stay up.
    free_release_products(runtime)?;
    let release_environment = Tier::Release.release_environment(runtime.host());
    let engine_environment = core_cargo_environment(runtime, &release_environment);
    let app_environment = app_cargo_environment(runtime, &release_environment);
    runtime.total(|| {
        runtime.phase("INSTALLER - engine + Vite + exe + NSIS setup", || {
            runtime.run(
                "npm",
                ["run", "engine"],
                &app_dir(runtime),
                &engine_environment,
            )?;
            runtime.run(
                "npx",
                ["tauri", "build", "--bundles", "nsis"],
                &app_dir(runtime),
                &app_environment,
            )
        })?;
        let setup = newest_windows_setup(runtime, &release_dir(runtime).join("bundle/nsis"))?;
        let name = setup.file_name().ok_or_else(|| {
            BuildError::new(format!("installer has no file name: {}", setup.display()))
        })?;
        require_installer_processes_stopped(runtime)?;
        let destination = windows_installer_home(runtime).join(name);
        runtime.wait_unlocked(&destination)?;
        runtime.create_directory(parent_directory(&destination)?)?;
        runtime.copy_file(&setup, &destination)?;
        runtime.print_artifact(&destination, "INSTALLER SUCCESS")?;
        runtime.reveal(&destination)
    })
}

pub(crate) fn engine(runtime: &Runtime) -> BuildResult<()> {
    runtime.require_program("cargo")?;
    free_exact_executable(runtime, &engine_binary(runtime), "gitdash engine")?;
    let engine_step = || {
        runtime.phase("ENGINE - cargo build --release, core/", || {
            runtime.run(
                "cargo",
                ["build", "--release", "--manifest-path", "core/Cargo.toml"],
                runtime.root(),
                &core_cargo_environment(runtime, &[]),
            )
        })
    };
    match runtime.host() {
        Host::Windows => runtime.total(|| {
            engine_step()?;
            let published = windows_published_engine(runtime);
            free_exact_executable(runtime, &published, "published gitdash engine")?;
            runtime.create_directory(parent_directory(&published)?)?;
            runtime.copy_file(&engine_binary(runtime), &published)?;
            runtime.print_artifact(&published, "ENGINE OK - gitdash")
        }),
        Host::Macos => {
            let published_engine =
                runtime.artifact_path(PROJECT_ID, engine_store_relative(runtime))?;
            runtime.wait_unlocked(&published_engine)?;
            runtime.total(|| {
                engine_step()?;
                free_exact_executable(runtime, &engine_binary(runtime), "gitdash engine")?;
                runtime.run(
                    "zsh",
                    [
                        runtime.path(NATIVE_SCRIPT).as_os_str(),
                        "sign-engine".as_ref(),
                        engine_binary(runtime).as_os_str(),
                    ],
                    runtime.root(),
                    &[],
                )?;
                free_exact_executable(runtime, &published_engine, "published gitdash engine")?;
                let published = runtime.publish_artifact_file(
                    PROJECT_ID,
                    &engine_binary(runtime),
                    engine_store_relative(runtime),
                )?;
                runtime.print_artifact(&published, "ENGINE OK - gitdash")
            })
        }
    }
}

/// Builds the SwiftUI app, GitDash on macOS, and installs it in /Applications over the Tauri app
/// it replaces: both carry `BUNDLE_ID`.
pub(crate) fn app_self(runtime: &Runtime) -> BuildResult<()> {
    if runtime.host() != Host::Macos {
        return Err(BuildError::new("app-self is available only on macOS"));
    }
    runtime.total(|| {
        let built = build_swiftui(runtime)?;
        let (installed, _) = runtime.phase(
            &format!("[{0}/{0}] INSTALL", SWIFTUI_STEPS.len() + 1),
            || {
                let relative = PathBuf::from("app-self").join(NATIVE_BUNDLE);
                let destination = runtime.artifact_path(PROJECT_ID, &relative)?;
                free_exact_executable(
                    runtime,
                    &destination.join("Contents/MacOS").join(NATIVE_EXECUTABLE),
                    "published GitDash",
                )?;
                runtime.publish_artifact_directory(PROJECT_ID, &built, &relative)?;
                runtime.install_macos_app(&built, &[BUNDLE_ID, LEGACY_BUNDLE_ID])
            },
        )?;
        runtime.launch_macos_app(&installed)
    })
}

/// Publishes the SwiftUI app to the artifact store without installing it.
pub(crate) fn native(runtime: &Runtime) -> BuildResult<()> {
    if runtime.host() != Host::Macos {
        return Err(BuildError::new("build native needs macOS"));
    }
    runtime.total(|| {
        let built = build_swiftui(runtime)?;
        runtime.phase(
            &format!("[{0}/{0}] NATIVE PUBLISH", SWIFTUI_STEPS.len() + 1),
            || {
                let relative = PathBuf::from("native").join(NATIVE_BUNDLE);
                let destination = runtime.artifact_path(PROJECT_ID, &relative)?;
                free_exact_executable(
                    runtime,
                    &destination.join("Contents/MacOS").join(NATIVE_EXECUTABLE),
                    "SwiftUI GitDash",
                )?;
                runtime.publish_artifact_directory(PROJECT_ID, &built, &relative)?;
                println!("  {}", destination.display());
                Ok(())
            },
        )?;
        Ok(())
    })
}

/// Every step is a subcommand of `mac/scripts/build.sh`, the one implementation the Builder and a
/// developer share; the Builder adds the order. The Swift binding is committed source, as the
/// TypeScript contracts are for the Tauri build: regenerating it is `npm run bindings`, never a build.
const SWIFTUI_STEPS: [(&str, &[&str]); 5] = [
    ("ENGINE - cargo release", &["engine"]),
    ("RUST LIBRARY - cargo native-release", &["ffi", "release"]),
    ("PROJECT - XcodeGen", &["project"]),
    ("APP - xcodebuild Release", &["xcode", "release"]),
    ("SIGN - engine, then app", &["sign", "release"]),
];

/// Returns the signed Release bundle, verified.
fn build_swiftui(runtime: &Runtime) -> BuildResult<PathBuf> {
    runtime.ensure_node_modules(&app_dir(runtime))?;
    let script = runtime.path(NATIVE_SCRIPT).display().to_string();
    // The script places the engine and the library in the checkout's own target directories,
    // and Xcode's output and package checkouts in the Builder's folders, whatever the caller set.
    let environment = [
        ("CARGO_TARGET_DIR".to_owned(), None),
        (
            "GITDASH_DERIVED_DATA".to_owned(),
            Some(runtime.path(NATIVE_DERIVED_DATA).display().to_string()),
        ),
        (
            "GITDASH_SOURCE_PACKAGES".to_owned(),
            Some(runtime.path(NATIVE_SOURCE_PACKAGES).display().to_string()),
        ),
    ];
    for (index, (label, arguments)) in SWIFTUI_STEPS.iter().enumerate() {
        runtime.phase(
            &format!("[{}/{}] SWIFTUI {label}", index + 1, SWIFTUI_STEPS.len() + 1),
            || {
                runtime.run(
                    "zsh",
                    std::iter::once(script.as_str()).chain(arguments.iter().copied()),
                    runtime.root(),
                    &environment,
                )
            },
        )?;
    }
    let built = runtime
        .path(NATIVE_DERIVED_DATA)
        .join("Build/Products/Release")
        .join(NATIVE_BUNDLE);
    runtime.run(
        "codesign",
        ["--verify", "--deep", "--strict", &built.display().to_string()],
        runtime.root(),
        &[],
    )?;
    Ok(built)
}

fn newest_windows_setup(runtime: &Runtime, directory: &Path) -> BuildResult<PathBuf> {
    runtime
        .newest_entry(directory, "-setup.exe")
        .or_else(|_| runtime.newest_entry(directory, ".exe"))
}
