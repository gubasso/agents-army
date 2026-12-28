//! The folder of packages, with the real `uv` and no network.

use std::time::{Duration, SystemTime};

use crate::support::{PYTHON, World, set_last_use};

/// Run `uv` in an own network with no way out.
fn uv(world: &World, words: &[&str]) -> (i32, String) {
    world.install_cage(&[]);
    let mut argv = vec!["cage", "--no-network", "--", "uv"];
    argv.extend(words);
    let terminal = world.in_terminal(&argv);
    let code = crate::support::wait_up_to(std::time::Duration::from_secs(60), "end of uv", || {
        terminal.end()
    });
    (code, terminal.screen())
}

#[test]
fn a_package_of_the_folder_installs_with_its_needs() {
    let world = World::before_setup();
    let packages = world.install_python_scripts();
    packages.add_wheel("colors", "1.0.0", &[], "BLUE = 'blue'\n");
    packages.add_wheel(
        "helper",
        "2.0.0",
        &["colors==1.0.0"],
        "from colors import BLUE\n",
    );
    let index = packages.dir.display().to_string();
    world.write("~/a.py", "import helper\nprint('it is', helper.BLUE)\n");

    let (code, text) = uv(
        &world,
        &[
            "run",
            "--no-project",
            "--python",
            PYTHON,
            "--default-index",
            &index,
            "--index-strategy",
            "first-index",
            "--find-links",
            &index,
            "--no-index",
            "--with",
            "helper",
            "a.py",
        ],
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("it is blue"), "{text}");
}

#[test]
fn a_package_of_source_code_leaves_a_mark_when_its_code_runs() {
    let world = World::before_setup();
    let packages = world.install_python_scripts();
    let mark = world.path("~/built");
    packages.add_source_only("raw", "1.0.0", &mark);
    let index = packages.dir.display().to_string();
    let words = [
        "pip",
        "compile",
        "--python",
        PYTHON,
        "--no-index",
        "--find-links",
        &index,
    ];
    world.write("~/raw.in", "raw\n");

    let mut only_wheels = words.to_vec();
    only_wheels.extend(["--only-binary", ":all:", "raw.in"]);
    let (code, text) = uv(&world, &only_wheels);
    assert_ne!(code, 0, "{text}");
    assert!(!mark.exists());

    let mut any = words.to_vec();
    any.push("raw.in");
    let (code, text) = uv(&world, &any);
    assert_ne!(code, 0, "{text}");
    assert!(mark.exists(), "{text}");
}

#[test]
fn the_environment_of_the_scripts_comes_from_the_folder() {
    let world = World::before_setup();
    let packages = world.install_python_scripts();
    let project = world
        .path("~/.config/agents-army/scripts")
        .display()
        .to_string();

    let (code, text) = uv(&world, &["run", "--project", &project, "ruff", "--version"]);
    assert_eq!(code, 0, "{text}");
    let version = format!("ruff {}", packages.version_of("ruff"));
    assert!(text.contains(&version), "{text}");
}

#[test]
fn the_last_use_of_an_environment_goes_back_in_time() {
    let world = World::before_setup();
    assert!(world.package_environments().is_empty());
    let folder = "~/.local/share/agents-army/python/envs/one";
    world.write(&format!("{folder}/last-used"), "");
    let environments = world.package_environments();
    assert_eq!(environments, [world.path(folder)]);

    let ago = Duration::from_hours(31 * 24);
    set_last_use(&environments[0], ago);
    let file = std::fs::metadata(environments[0].join("last-used")).unwrap();
    let age = SystemTime::now().duration_since(file.modified().unwrap());
    let age = age.unwrap();
    assert!(age >= ago && age < ago + Duration::from_mins(1), "{age:?}");
}
