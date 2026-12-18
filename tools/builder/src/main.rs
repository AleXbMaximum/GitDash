mod build;
mod maintenance;
mod project;

use std::process::ExitCode;

use builder_core::{
    normalize_standard_command, parse_common_args, parse_tier_selection,
    project_root_from_environment, standard_project_command, BuildError, BuildResult, CleanLevel,
    Runtime,
};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!();
            eprintln!("  GITDASH BUILDER FAILED: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> BuildResult<()> {
    let args = parse_common_args()?;
    let root = project_root_from_environment(project::PROJECT_ID)?;
    let runtime = Runtime::new(root, &args)?;
    let command = if args.command.is_empty() {
        interactive_command(&runtime)?
    } else {
        normalize_command(&args.command)?
    };
    let _operation_lock = if command_requires_operation_lock(&command) {
        Some(runtime.acquire_operation_lock()?)
    } else {
        None
    };
    if command_requires_adopted_outputs(&command) {
        maintenance::adopt_legacy_windows_outputs(&runtime)?;
    }

    match command.as_slice() {
        [action] if action == "quit" => Ok(()),
        [action] if action == "dev" => build::dev(&runtime),
        [action, target] if action == "build" && target == "installer" => {
            build::installer(&runtime)
        }
        [action, target] if action == "build" && target == "engine" => build::engine(&runtime),
        [action, target] if action == "build" && target == "native" => build::native(&runtime),
        [action, selection] if action == "build" => {
            build::tiers(&runtime, &parse_tier_selection(selection)?)
        }
        [action] if action == "test" => maintenance::test_engine(&runtime),
        [action, tier] if action == "run" => maintenance::run_tier(&runtime, tier),
        [action] if action == "kill" => maintenance::kill_only(&runtime),
        [action] if action == "unlock" => maintenance::kill_and_unlock(&runtime),
        [action] if action == "clean" => maintenance::clean(&runtime, CleanLevel::Build),
        [action, level] if action == "clean" => {
            maintenance::clean(&runtime, CleanLevel::parse(level)?)
        }
        [action] if action == "app-self" => build::app_self(&runtime),
        [action] if action == "reveal" => maintenance::reveal(&runtime),
        [action] if action == "doctor" => maintenance::doctor(&runtime),
        [action] if action == "info" => maintenance::info(&runtime),
        [action] if action == "help" => {
            maintenance::print_help();
            Ok(())
        }
        _ => Err(BuildError::new(format!(
            "unknown GitDash builder command: {}",
            command.join(" ")
        ))),
    }
}

fn interactive_command(runtime: &Runtime) -> BuildResult<Vec<String>> {
    standard_project_command(runtime, "GitDash Builder")
}

fn normalize_command(input: &[String]) -> BuildResult<Vec<String>> {
    Ok(normalize_standard_command(input))
}

fn command_requires_operation_lock(command: &[String]) -> bool {
    command.first().is_some_and(|action| {
        matches!(
            action.as_str(),
            "dev" | "build" | "test" | "run" | "kill" | "unlock" | "clean" | "app-self"
        )
    })
}

/// Commands that read or write a packaged output, so Windows outputs left in their old homes
/// must be in the output home before they run. Purge is left out: it removes both homes, and
/// filling one first would change a target Builder General has already planned.
fn command_requires_adopted_outputs(command: &[String]) -> bool {
    match command {
        [action] => action == "clean",
        [action, value] => match action.as_str() {
            "clean" => CleanLevel::parse(value).is_ok_and(|level| level != CleanLevel::Purge),
            // `build installer` adopts first so an old same-name setup can
            // never overwrite the fresh installer.
            "build" => {
                value == "engine" || value == "installer" || parse_tier_selection(value).is_ok()
            }
            "run" => builder_core::BuildTier::parse(value).is_ok(),
            _ => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        command_requires_adopted_outputs, command_requires_operation_lock, normalize_command,
    };

    #[test]
    fn output_touching_commands_adopt_legacy_outputs_first() {
        for command in [
            vec!["clean".to_owned()],
            vec!["clean".to_owned(), "deep".to_owned()],
            vec!["build".to_owned(), "dist".to_owned()],
            vec!["build".to_owned(), "123".to_owned()],
            vec!["build".to_owned(), "engine".to_owned()],
            vec!["build".to_owned(), "installer".to_owned()],
            vec!["run".to_owned(), "dist".to_owned()],
        ] {
            assert!(command_requires_adopted_outputs(&command), "{command:?}");
        }
        for command in [
            vec!["clean".to_owned(), "purge".to_owned()],
            vec!["dev".to_owned()],
            vec!["run".to_owned(), "dev".to_owned()],
            vec!["test".to_owned()],
            vec!["kill".to_owned()],
            vec!["unlock".to_owned()],
            vec!["doctor".to_owned()],
            vec!["build".to_owned(), "native".to_owned()],
        ] {
            assert!(!command_requires_adopted_outputs(&command), "{command:?}");
        }
    }

    #[test]
    fn numeric_menu_aliases_map_to_named_commands() {
        assert_eq!(
            normalize_command(&["2".to_owned()]).unwrap(),
            ["build", "2"]
        );
        assert_eq!(
            normalize_command(&["123".to_owned()]).unwrap(),
            ["build", "123"]
        );
        assert_eq!(
            normalize_command(&["s".to_owned()]).unwrap(),
            ["run", "dist"]
        );
        assert_eq!(normalize_command(&["C".to_owned()]).unwrap(), ["clean"]);
        assert_eq!(
            normalize_command(&["CLEAN".to_owned(), "DEEP".to_owned()]).unwrap(),
            ["clean", "deep"]
        );
        assert_eq!(
            normalize_command(&["CLEAN".to_owned(), "PURGE".to_owned()]).unwrap(),
            ["clean", "purge"]
        );
    }

    #[test]
    fn state_changing_commands_require_the_operation_lock() {
        for action in [
            "dev", "build", "test", "run", "kill", "unlock", "clean", "app-self",
        ] {
            assert!(command_requires_operation_lock(&[action.to_owned()]));
        }
        for action in ["quit", "reveal", "doctor", "info", "help"] {
            assert!(!command_requires_operation_lock(&[action.to_owned()]));
        }
    }
}
