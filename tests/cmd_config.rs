//! The command `config` of the real binary.

#![allow(clippy::unwrap_used)]

#[path = "support/support.rs"]
mod support;

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use rustix::fs::{CWD, FileType, Mode, mknodat};
use serde_json::{Value, json};
use support::{Output, Project, World};

const CONFIG: &str = "~/.config/agents-army/config.toml";

fn rows(output: &Output) -> Vec<Vec<&str>> {
    let lines = output.stdout.lines();
    lines.map(|line| line.split('\t').collect()).collect()
}

fn keys(output: &Output) -> Vec<&str> {
    rows(output).into_iter().map(|row| row[0]).collect()
}

/// A token whose parts stand apart, so that this file holds none.
fn token() -> String {
    ["ghp", "_", "x7Kq2ZtV9mWc4RbN8sLd3HfJ6gPy1TaE5uQo"].concat()
}

// VERIFIES config:options-show-what-exists
#[test]
fn options_need_no_service_and_show_each_field() {
    let world = World::without_service();
    let all = world.user(&["config", "options"]).ok();
    for row in rows(&all) {
        assert_eq!(row.len(), 5, "{all}");
        assert!(row.iter().all(|field| !field.is_empty()), "{all}");
    }
    let jobs = world.user(&["config", "options", "run.jobs"]).ok();
    let [row] = &rows(&jobs)[..] else {
        panic!("more than one key: {jobs}");
    };
    assert_eq!(row[..2], ["run.jobs", "integer"]);
    assert_eq!(row[3], "4");
}

// VERIFIES config:options-show-what-exists
#[test]
fn related_keys_stand_together_and_the_values_have_the_same_order() {
    let world = World::new();
    let tables = |keys: Vec<&str>| {
        let first = |key: &str| key.split('.').next().unwrap_or(key).to_owned();
        let mut tables: Vec<String> = keys.into_iter().map(first).collect();
        tables.dedup();
        tables.retain(|table| table != "projects");
        tables
    };
    let options = world.user(&["config", "options"]).ok();
    let of_the_options = tables(keys(&options));
    let expected = [
        "agents", "ranks", "general", "places", "messages", "refresh", "inbox", "run", "scripts",
    ];
    assert_eq!(of_the_options, expected);

    world.configure("[scripts.checks]\nlint = \"off\"\n");
    let list = world.user(&["config", "list"]).ok();
    let lines = list.stdout.lines();
    let shown = lines.filter_map(|line| line.split('\t').nth(2));
    let shown = shown.map(|value| value.split('=').next().unwrap_or(value));
    assert_eq!(tables(shown.collect()), expected);
    let json = world.user(&["config", "list", "--json"]).ok().stdout;
    let place = |field: &str| json.find(&format!("\"{field}\":")).unwrap();
    assert!(place("schema_version") < place("context"));
    assert!(place("context") < place("settings"));
}

// VERIFIES config:options-show-what-exists
#[test]
fn options_with_the_start_of_a_key_show_its_keys() {
    let world = World::without_service();
    let all = world.user(&["config", "options"]).ok();
    let run = world.user(&["config", "options", "run"]).ok();
    let expected: Vec<&str> = keys(&all)
        .into_iter()
        .filter(|key| key.starts_with("run"))
        .collect();
    assert_eq!(keys(&run), expected);

    // A name of the user stands in the place of the word in brackets.
    let worker = world.user(&["config", "options", "ranks.worker"]).ok();
    assert_ne!(keys(&worker), Vec::<&str>::new());
    assert!(keys(&worker).iter().all(|key| key.starts_with("ranks.")));

    let nothing = world.user(&["config", "options", "nothing"]).ends_with(2);
    let _ = nothing.error_says("nothing").error_says("config options");
}

// VERIFIES config:options-show-what-exists
#[test]
fn options_have_the_same_content_as_json() {
    let world = World::without_service();
    let lines = world.user(&["config", "options"]).ok();
    let json = world.user(&["config", "options", "--json"]).ok().json();
    assert_eq!(json["schema_version"], 1);
    let options = json["options"].as_array().unwrap();
    let of_json: Vec<&str> = options
        .iter()
        .map(|option| option["key"].as_str().unwrap())
        .collect();
    assert_eq!(of_json, keys(&lines));
    for (option, row) in options.iter().zip(rows(&lines)) {
        assert_eq!(option["type"], row[1]);
        assert_eq!(option["accepted"].as_str().unwrap_or("-"), row[2]);
        assert_eq!(option["default"].is_null(), row[3] == "-", "{option}");
        assert_eq!(option["description"], row[4]);
        assert_eq!(option["secret"], false);
    }
}

// VERIFIES config:options-show-what-exists
#[test]
fn each_listed_option_is_a_key_that_get_knows() {
    let world = World::new();
    let list = world.user(&["config", "list"]).ok();
    for row in rows(&list) {
        let (key, _) = row[2].split_once('=').unwrap();
        let options = world.user(&["config", "options", key]).ok();
        assert_eq!(keys(&options).len(), 1, "{key}: {options}");
    }
}

// VERIFIES config:secret-is-no-value
#[test]
fn a_secret_stops_the_configuration_and_is_never_shown() {
    let world = World::new();
    let token = token();
    world.configure(&format!(
        "[run]\njobs = 2\n\n[[agents.list]]\nid = \"claude\"\ncommand = [\"claude\"]\nargs = [\"--key={token}\"]\n"
    ));
    let place = format!("{}:7", world.path(CONFIG).display());
    for words in [
        &["config", "list"][..],
        &["config", "list", "--json"],
        &["config", "get", "run.jobs"],
        &["config", "get", "agents.list", "--all-levels"],
        &["config", "get", "agents.list", "--json"],
    ] {
        let refused = world.user(words).ends_with(78).never_says(&token);
        let _ = refused.error_says(&place).error_says("agents.list");
    }
    let state = world.snapshot("~/.local/state/agents-army");
    let log_holds_it =
        |(_, content): &(u32, Vec<u8>)| String::from_utf8_lossy(content).contains(&token);
    assert!(!state.values().any(log_holds_it));
}

// VERIFIES config:secret-is-no-value
#[test]
fn a_secret_in_a_text_that_is_no_toml_is_never_shown() {
    let world = World::new();
    let token = token();
    world.configure(&format!("[[agents.list]]\nargs = [\"{token}\"\n"));
    for words in [&["config", "list"][..], &["doctor", "config"]] {
        for json in [None, Some("--json")] {
            let words: Vec<&str> = words.iter().copied().chain(json).collect();
            let _ = world.user(&words).ends_with(78).never_says(&token);
        }
    }
}

// VERIFIES program:machine-output-is-clean
#[test]
fn an_error_with_json_is_one_value_too() {
    let world = World::new();
    let wrong = [
        (&["config", "get", "run.job", "--json"][..], 2),
        (&["config", "get", "--json"], 2),
        (&["config", "list", "--project", "/", "--json"], 1),
    ];
    for (words, code) in wrong {
        let output = world.user(words).ends_with(code);
        let json = output.json();
        assert_eq!(json["schema_version"], 1);
        for field in ["code", "what", "why", "next"] {
            let text = json["error"][field].as_str().unwrap_or_default();
            assert!(!text.is_empty(), "no `{field}` in {output}");
        }
        assert_ne!(output.stderr, "");
    }
}

// VERIFIES program:files-follow-the-xdg-folders
#[test]
fn without_the_folder_of_the_sockets_each_command_names_it() {
    let world = World::new();
    for words in [
        &["config", "list"][..],
        &["config", "get", "run.jobs"],
        &["config", "options"],
        &["service", "run"],
    ] {
        let command = world.command(words).without_env("XDG_RUNTIME_DIR");
        let _ = command.run().ends_with(1).error_says("XDG_RUNTIME_DIR");
    }
    for words in [&["--version"][..], &["--help"], &["doctor", "config"]] {
        let command = world.command(words).without_env("XDG_RUNTIME_DIR");
        let _ = command.run().ok();
    }
}

// VERIFIES program:files-follow-the-xdg-folders
#[test]
fn a_command_of_a_soldier_needs_no_folder_of_the_sockets() {
    let world = World::new();
    let shop = world.project("shop");
    let one = world.open("one", "captain", &shop.dir);
    let _ = world.open("two", "worker", &shop.dir);
    let id = one.ask("Which way?");
    let file = "~/.local/state/agents-army/scratch/one/brief.md";
    world.write(file, support::BRIEF);
    let brief = world.path(file);
    let brief = brief.to_str().unwrap();
    let run = |words: &[&str]| {
        let start = ["env", "-u", "XDG_RUNTIME_DIR", "agents-army"];
        one.run_program(&[&start[..], words].concat())
    };
    for (words, part) in [
        (&["whoami"][..], "one"),
        (&["list"], "two"),
        (&["pending"], id.as_str()),
        (&["focus", "two"], "two"),
        (&["message", "two", "info: hello."], "`two`"),
        (&["message", "list"], "hello."),
        (&["message", "show", "m1"], ""),
        (&["ask", "Why?", "--context", "It is new.", "--open"], "id="),
        (&["task", "list"], ""),
        (&["agent", "list"], "claude"),
        (&["agent", "settings", "claude"], ""),
        (&["event", "prompt"], ""),
        (&["config", "list"], "run.jobs"),
        (&["config", "get", "run.jobs"], ""),
        (&["config", "options"], "run.jobs"),
        (&["rules", "show", "worker"], ""),
        (&["doctor", "config"], ""),
        (
            &["open", "worker", "--name", "three", "--brief", brief],
            "three",
        ),
    ] {
        let output = run(words).ok().says(part);
        assert!(!output.stderr.contains("XDG_RUNTIME_DIR"), "{output}");
    }
    assert_eq!(world.soldier("one")["state"], "working");
    // Only the service knows which soldiers run.
    let agents = run(&["doctor", "agents"]);
    assert!(!agents.stdout.contains("XDG_RUNTIME_DIR"), "{agents}");
    // The service itself makes the sockets.
    let service = world.command(&["service", "run"]);
    let _ = service
        .without_env("XDG_RUNTIME_DIR")
        .run()
        .ends_with(1)
        .error_says("XDG_RUNTIME_DIR");
    // An empty variable names no socket.
    let words = ["-u", "XDG_RUNTIME_DIR", "AGENTS_ARMY_SOCKET="];
    let words = [&["env"][..], &words, &["agents-army", "list"]].concat();
    let _ = one
        .run_program(&words)
        .ends_with(1)
        .error_says("XDG_RUNTIME_DIR");
    // Without the folder, the command cannot know whether a service runs.
    world.service.stop();
    let _ = run(&["whoami"])
        .ends_with(1)
        .error_says("service/not-running")
        .error_says("soldiers/one/sock")
        .error_says("the service does not run, or it knows no such soldier");
}

// VERIFIES service:missing-service-is-named
#[test]
fn without_a_service_the_error_names_the_next_step() {
    let world = World::without_service();
    let list = world.user(&["config", "list"]).ends_with(1);
    let _ = list.error_says("agents-army service restart");
}

// VERIFIES config:one-key-shows-every-level
#[test]
fn a_level_shows_the_key_that_it_falls_back_to() {
    let world = World::new();
    world.enable_agent("codex", &["codex"], "codex");
    world.configure("[agents]\ndefault = \"codex\"\n");
    let words = [
        "config",
        "get",
        "ranks.worker.agent",
        "--all-levels",
        "--json",
    ];
    let json = world.user(&words).ok().json();
    let settings = json["settings"].as_array().unwrap();
    let found: Vec<(&Value, &Value)> = settings
        .iter()
        .map(|setting| (&setting["value"], &setting["level"]))
        .collect();
    assert_eq!(found[0], (&"codex".into(), &"user".into()));
    assert_eq!(found[1], (&"claude".into(), &"default".into()));
}

/// The value of a key and its level, as `config get` shows them in a folder.
#[track_caller]
fn value_in(world: &World, folder: &Path, key: &str) -> (Value, Value) {
    let output = world
        .user_in(folder, &["config", "get", key, "--json"])
        .ok();
    let mut setting = output.json()["settings"][0].take();
    (setting["value"].take(), setting["level"].take())
}

#[track_caller]
fn project_in(world: &World, folder: &Path) -> Value {
    let output = world.user_in(folder, &["config", "list", "--json"]).ok();
    output.json()["context"]["project"].take()
}

fn make_pipe(path: &Path) {
    mknodat(CWD, path, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();
}

// VERIFIES config:list-shows-the-values-in-use
#[test]
fn a_pipe_in_place_of_a_file_stops_no_caller() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let link = fs::read_to_string(login.join(".git")).unwrap();
    let own = Path::new(link.trim().strip_prefix("gitdir: ").unwrap()).to_owned();
    let git = shop.dir.join(".git");
    let pipe = world.path("~/pipe");
    fs::create_dir(&pipe).unwrap();
    make_pipe(&pipe.join(".git"));
    let _ = world.user_in(&pipe, &["config", "list"]).ok();

    for file in [own.join("commondir"), git.join("config"), git.join("HEAD")] {
        fs::remove_file(&file).unwrap();
        make_pipe(&file);
        for folder in [&login, &shop.dir] {
            // Each answer is right here, if it comes.
            let _ = world.user_in(folder, &["config", "list"]);
        }
        let _ = world.user(&["config", "list"]).ok();
    }

    fs::create_dir_all(world.path(CONFIG).parent().unwrap()).unwrap();
    let place = world.path(CONFIG).display().to_string();
    make_pipe(&world.path("~/real"));
    std::os::unix::fs::symlink(world.path("~/real"), world.path(CONFIG)).unwrap();
    for words in [&["config", "list"][..], &["doctor", "config"]] {
        let output = world.user(words).ends_with(78);
        assert!(output.text().contains(&place), "{output}");
    }
}

// VERIFIES config:list-shows-the-values-in-use
#[test]
fn a_file_that_is_too_large_is_not_read() {
    let world = World::new();
    world.configure(&"#".repeat(1024 * 1024 + 1));
    let _ = world
        .user(&["config", "list"])
        .ends_with(78)
        .error_says("larger");
}

/// Each of the folders shows the same root.
#[track_caller]
fn all_have_the_root(world: &World, root: &Path, folders: &[&Path]) {
    for folder in folders {
        let found = project_in(world, folder);
        assert_eq!(found, root.display().to_string(), "{}", folder.display());
    }
}

/// Add a worktree with a branch of the same name, and give its folder.
fn add_worktree(shop: &Project, from: &Path, path: &str) -> PathBuf {
    let _ = shop.git_in(from, &["worktree", "add", "--quiet", "-b", "one", path]);
    fs::canonicalize(from.join(path)).unwrap()
}

// VERIFIES config:highest-level-wins
#[test]
fn the_root_of_a_checkout_is_the_checkout() {
    let world = World::new();
    let shop = world.project("shop");
    let deep = shop.dir.join("a/b");
    fs::create_dir_all(&deep).unwrap();
    all_have_the_root(
        &world,
        &shop.dir,
        &[&shop.dir, &deep, &shop.dir.join(".git")],
    );
}

// VERIFIES config:highest-level-wins
#[test]
fn the_root_of_a_linked_worktree_is_the_main_checkout() {
    let world = World::new();
    let shop = world.project("shop");
    let login = shop.worktree("login");
    let deep = login.join("a/b");
    fs::create_dir_all(&deep).unwrap();
    all_have_the_root(&world, &shop.dir, &[&login, &deep]);
}

// VERIFIES config:highest-level-wins
#[test]
fn the_root_of_a_submodule_is_its_own_checkout() {
    let world = World::new();
    let shop = world.project("shop");
    let source = shop.dir.display().to_string();
    let allow = "protocol.file.allow=always";
    let _ = shop.git(&["-c", allow, "submodule", "add", "--quiet", &source, "part"]);
    let part = shop.dir.join("part");
    let worktree = add_worktree(&shop, &part, "../../part@one");
    all_have_the_root(&world, &part, &[&part, &worktree]);

    // Git moves the name of the checkout to another file of the git folder.
    let _ = shop.git_in(&part, &["sparse-checkout", "set", "a"]);
    let own = shop.dir.join(".git/modules/part");
    let has_it = |file: &str| {
        let text = fs::read_to_string(own.join(file)).unwrap();
        text.contains("worktree = ")
    };
    assert!(has_it("config.worktree") && !has_it("config"));
    all_have_the_root(&world, &part, &[&part, &worktree]);
    all_have_the_root(&world, &shop.dir, &[&shop.dir]);
}

// VERIFIES config:highest-level-wins
#[test]
fn the_root_of_a_hidden_git_folder_is_the_folder_that_names_it() {
    let world = World::new();
    let shop = world.project("shop");
    let above = world.path("~/above");
    let hidden = above.join(".bare");
    let source = shop.dir.display().to_string();
    let _ = shop.git(&[
        "clone",
        "--quiet",
        "--bare",
        &source,
        &hidden.display().to_string(),
    ]);
    fs::write(above.join(".git"), "gitdir: ./.bare\n").unwrap();
    let _ = shop.git_in(&hidden, &["config", "core.bare", "false"]);
    let worktree = add_worktree(&shop, &above, "one");
    all_have_the_root(&world, &above, &[&above, &worktree, &hidden]);
}

// VERIFIES config:highest-level-wins
#[test]
fn a_bare_repository_is_no_project() {
    let world = World::new();
    let shop = world.project("shop");
    let bare = world.path("~/store/shop.git");
    let source = shop.dir.display().to_string();
    let _ = shop.git(&[
        "clone",
        "--quiet",
        "--bare",
        &source,
        &bare.display().to_string(),
    ]);
    let worktree = add_worktree(&shop, &bare, "../one");
    // Git can move the value to another file.
    let _ = shop.git_in(&bare, &["config", "extensions.worktreeConfig", "true"]);
    let none = |name: &str| {
        for folder in [&bare, &worktree] {
            let list = world.user_in(folder, &["config", "list", "--json"]).ok();
            assert_eq!(list.json()["context"]["project"], Value::Null, "{name}");
            let folder = folder.display().to_string();
            let words = ["config", "list", "--project", &folder];
            let _ = world.user(&words).refused().error_says("no main checkout");
            let _ = world.user(&["list", "--dir", &folder]).refused();
        }
    };
    none("config");
    let _ = shop.git_in(&bare, &["config", "--unset", "core.bare"]);
    fs::write(bare.join("config.worktree"), "[core]\n\tbare = true\n").unwrap();
    none("config.worktree");
}

// VERIFIES config:highest-level-wins
#[test]
fn the_root_of_a_separate_git_folder_comes_from_the_folder_of_the_call() {
    let world = World::new();
    world.enable_agent("codex", &["codex"], "codex");
    let shop = world.project("shop");
    let checkout = world.path("~/apart");
    let store = world.path("~/store/apart.git");
    fs::create_dir_all(store.parent().unwrap()).unwrap();
    let option = format!("--separate-git-dir={}", store.display());
    let source = shop.dir.display().to_string();
    let to = checkout.display().to_string();
    let _ = shop.git(&["clone", "--quiet", &option, &source, &to]);
    let worktree = add_worktree(&shop, &checkout, "../apart@one");
    let below = checkout.join("a/b");
    fs::create_dir_all(&below).unwrap();
    all_have_the_root(&world, &checkout, &[&checkout, &below]);
    all_have_the_root(&world, &worktree, &[&worktree]);
    let list = world.user_in(&store, &["config", "list", "--json"]).ok();
    assert_eq!(list.json()["context"]["project"], Value::Null);

    // A soldier tells the root of its repository, and of no other one.
    let captain = world.open("captain-apart", "captain", &checkout);
    let root_in = |folder: &Path| {
        let line = format!(
            "cd '{}' && agents-army config list --json",
            folder.display()
        );
        let list = captain.run_program(&["bash", "-c", &line]).ok();
        list.json()["context"]["project"].clone()
    };
    assert_eq!(root_in(&worktree), checkout.display().to_string());
    let login = shop.worktree("login");
    assert_eq!(root_in(&login), shop.dir.display().to_string());

    world.configure("[projects.\"~/apart\"]\nagent = \"codex\"\n");
    let agent = |folder: &Path| value_in(&world, folder, "agents.default").0;
    assert_eq!(agent(&checkout), "codex");
    assert_eq!(agent(&worktree), "claude");
    // With the value of git, each worktree has the main checkout.
    let _ = shop.git_in(&checkout, &["config", "core.worktree", &to]);
    all_have_the_root(&world, &checkout, &[&checkout, &worktree, &store]);
    assert_eq!(agent(&worktree), "codex");
}

// VERIFIES config:highest-level-wins
#[test]
fn the_checkout_in_the_configuration_of_git_counts_first() {
    let world = World::new();
    let shop = world.project("shop");
    let source = shop.dir.display().to_string();
    // The folder above names the git folder, and the git folder names another one.
    let above = world.path("~/above");
    let hidden = above.join(".bare");
    let hidden_name = hidden.display().to_string();
    let _ = shop.git(&["clone", "--quiet", "--bare", &source, &hidden_name]);
    fs::write(above.join(".git"), "gitdir: ./.bare\n").unwrap();
    let one = above.join("one");
    let _ = shop.git_in(
        &hidden,
        &["worktree", "add", "--quiet", "../one", "-b", "one"],
    );
    let other = world.path("~/other");
    fs::create_dir(&other).unwrap();
    let _ = shop.git_in(&hidden, &["config", "core.bare", "false"]);
    assert_eq!(project_in(&world, &one), above.display().to_string());
    // The value is relative to the git folder.
    let _ = shop.git_in(&hidden, &["config", "core.worktree", "../../other"]);
    // Nothing in that folder names this repository, so the value does not count.
    let folders = [&*above, &*one, &*hidden];
    all_have_the_root(&world, &above, &folders);
    let git = other.join(".git");
    let blog = world.project("blog");
    for repository in [blog.dir.join(".git"), world.path("~/missing")] {
        fs::write(&git, format!("gitdir: {}\n", repository.display())).unwrap();
        all_have_the_root(&world, &above, &folders);
    }
    fs::write(&git, "gitdir: ../above/.bare\n").unwrap();
    all_have_the_root(&world, &other, &[&other, &one, &hidden]);
    // The repository names the other folder now, and this one no more.
    all_have_the_root(&world, &above, &[&above]);
}

/// What the program says about a pointer that does not count.
const NO_POINTER: &str = "does not count, because its repository does not name this folder";

// VERIFIES config:highest-level-wins
#[test]
fn a_pointer_that_nobody_answers_gives_no_keys() {
    let world = World::new();
    world.enable_agent("codex", &["codex"], "codex");
    let shop = world.project("shop");
    let login = shop.worktree("login");
    world.configure("[projects.\"~/Projects/shop\"]\nagent = \"codex\"\n");
    let to_the_worktree = fs::read_to_string(login.join(".git")).unwrap();
    let to_the_project = format!("gitdir: {}\n", shop.dir.join(".git").display());
    let foreign = |name: &str| {
        let folder = world.path("~").join(name);
        fs::create_dir(&folder).unwrap();
        fs::canonicalize(folder).unwrap()
    };
    let (one, two, linked) = (foreign("one"), foreign("two"), foreign("linked"));
    fs::write(one.join(".git"), to_the_project).unwrap();
    fs::write(two.join(".git"), to_the_worktree).unwrap();
    std::os::unix::fs::symlink(shop.dir.join(".git"), linked.join(".git")).unwrap();
    for folder in [&one, &two, &linked] {
        all_have_the_root(&world, folder, &[folder]);
        assert_eq!(value_in(&world, folder, "agents.default").0, "claude");
        for words in [
            &["config", "list"][..],
            &["config", "get", "agents.default", "--json"],
            &["doctor", "config"],
            &["rules", "show", "captain"],
            &["open", "captain"],
        ] {
            let output = world.user_in(folder, words).ok().error_says(NO_POINTER);
            assert_eq!(output.stderr.matches(NO_POINTER).count(), 1, "{output}");
        }
    }
    for folder in [&shop.dir, &login] {
        assert_eq!(value_in(&world, folder, "agents.default").0, "codex");
        let list = world.user_in(folder, &["config", "list"]).ok();
        assert!(!list.stderr.contains(NO_POINTER), "{list}");
    }
}

// VERIFIES config:highest-level-wins
#[test]
fn the_watched_files_of_a_project_count_alone() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let watch = |folder: &Path| value_in(&world, folder, "run.watch");
    assert_eq!(watch(&shop.dir), (json!([]), json!("default")));
    world.configure(
        "[run]\nwatch = [\"a\", \"b\"]\n[projects.\"~/Projects/shop\".run]\nwatch = [\"c\"]\n",
    );
    assert_eq!(watch(&shop.dir), (json!(["c"]), json!("project")));
    assert_eq!(watch(&blog.dir), (json!(["a", "b"]), json!("user")));
}

/// The agent of a project and the options of its ranks belong to that project alone.
// VERIFIES config:highest-level-wins
#[test]
fn no_repository_takes_the_section_of_another_one() {
    let world = World::new();
    world.enable_agent("codex", &["codex"], "codex");
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    world.configure("[projects.\"~/Projects/shop\"]\nagent = \"codex\"\n");
    let own = shop.dir.display().to_string();
    let _ = blog.git(&["config", "core.worktree", &own]);
    assert_eq!(
        project_in(&world, &blog.dir),
        blog.dir.display().to_string()
    );
    let agent = |dir: &Path| value_in(&world, dir, "agents.default").0;
    assert_eq!(agent(&blog.dir), "claude");
    assert_eq!(agent(&shop.dir), "codex");
}

/// Only a worktree in the folder `worktrees` of a repository shares its project.
// VERIFIES config:highest-level-wins
#[test]
fn no_git_folder_joins_another_repository() {
    let world = World::new();
    let (shop, blog) = (world.project("shop"), world.project("blog"));
    let login = shop.worktree("login");
    world.configure(
        "[projects.\"~/Projects/shop\".ranks.worker]\nagent = \"claude\"\nquiet = false\n\
         [projects.\"~/Projects/shop\".ranks.captain]\nedits = true\n",
    );
    let keys = [
        ("ranks.worker.quiet", json!(false), json!(true)),
        ("ranks.captain.edits", json!(true), json!(false)),
    ];
    let place = blog.dir.join(".git/commondir");
    let of_shop = shop.dir.join(".git").display().to_string();
    for named in [&of_shop, "../../shop/.git", "../../missing"] {
        fs::write(&place, format!("{named}\n")).unwrap();
        all_have_the_root(&world, &blog.dir, &[&blog.dir, &blog.dir.join(".git")]);
        for (key, _, default) in &keys {
            let found = value_in(&world, &blog.dir, key);
            assert_eq!(found, (default.clone(), "default".into()), "{key}");
        }
    }
    let opened = world.user_in(&blog.dir, &["open"]).ok();
    let _ = opened.says("captain-blog");

    // A worktree can name its repository by a full path and through a link.
    std::os::unix::fs::symlink(world.path("~/Projects"), world.path("~/code")).unwrap();
    let through_a_link = world.path("~/code/shop/.git").display().to_string();
    let place = shop.dir.join(".git/worktrees/shop@login/commondir");
    assert!(place.is_file());
    for named in ["../..", &of_shop, &through_a_link] {
        fs::write(&place, format!("{named}\n")).unwrap();
        all_have_the_root(&world, &shop.dir, &[&login]);
        for (key, own, _) in &keys {
            let found = value_in(&world, &login, key);
            assert_eq!(found, (own.clone(), "project".into()), "{key}");
        }
    }
}

// VERIFIES config:list-shows-the-values-in-use
#[test]
fn list_holds_each_key() {
    let world = World::new();
    let options = world.user(&["config", "options"]).ok();
    let list = world.user(&["config", "list"]).ok();
    // A word in brackets stands for names that a file or the program gives.
    for key in keys(&options).iter().filter(|key| !key.contains('<')) {
        let line = format!("\t{key}=");
        assert!(list.stdout.contains(&line), "no `{key}` in {list}");
    }
}

// VERIFIES config:highest-level-wins
#[test]
fn one_section_wins_and_counts_alone() {
    let world = World::new();
    for id in ["codex", "pi"] {
        world.enable_agent(id, &[id], id);
    }
    let shop = world.project("shop");
    for (loser, winner) in [
        ("~/Projects/*", "~/Projects/shop"),
        // The exact path wins over each pattern, and `~` counts as the home folder.
        ("~/Projects/shop*", "~/Projects/shop"),
        ("~/Projects/***********", "~/Projects/shop"),
        ("*jects/shop", "~/P*"),
        // Two paths of one length.
        ("~/Projects/sho*", "~/Projects/*hop"),
    ] {
        let lost =
            format!("[projects.\"{loser}\"]\nagent = \"codex\"\nranks.worker.quiet = false\n");
        let won = format!("[projects.\"{winner}\"]\nagent = \"pi\"\n");
        for text in [[&*lost, &won].concat(), [&*won, &lost].concat()] {
            world.configure(&text);
            let found = value_in(&world, &shop.dir, "agents.default");
            assert_eq!(found, ("pi".into(), "project".into()), "{text}");
            // The section that lost gives no key that the other one lacks.
            let level = value_in(&world, &shop.dir, "ranks.worker.quiet").1;
            assert_eq!(level, "default", "{text}");
        }
    }
}

// VERIFIES config:highest-level-wins
#[test]
fn a_section_finds_its_project_through_a_link_and_a_worktree() {
    let world = World::new();
    world.enable_agent("codex", &["codex"], "codex");
    let shop = world.project("shop");
    let login = shop.worktree("login");
    std::os::unix::fs::symlink(world.path("~/Projects"), world.path("~/code")).unwrap();
    for path in ["~/code/shop", "~/code/sh*"] {
        world.configure(&format!("[projects.\"{path}\"]\nagent = \"codex\"\n"));
        for folder in [&shop.dir, &login] {
            let found = value_in(&world, folder, "agents.default");
            assert_eq!(found, ("codex".into(), "project".into()), "{path}");
        }
    }
    // Only the root names the project.
    shop.commit("src/main", "");
    for path in ["~/Projects/shop@login", "~/Projects/shop/src"] {
        world.configure(&format!("[projects.\"{path}\"]\nagent = \"codex\"\n"));
        for folder in [&shop.dir, &login] {
            let level = value_in(&world, folder, "agents.default").1;
            assert_ne!(level, "project", "{path}");
        }
    }
}

// VERIFIES config:highest-level-wins
#[test]
fn a_value_for_one_rank_counts_before_the_common_value() {
    let world = World::new();
    for id in ["claude-session", "codex", "codex-session", "pi"] {
        world.enable_agent(id, &[id], id);
    }
    let shop = world.project("shop");
    let user = "[agents]\ndefault = \"claude-session\"\n[ranks.worker]\nagent = \"codex\"\n";
    world.configure(user);
    let key = "ranks.worker.agent";
    let of_the_user = (Value::from("codex"), Value::from("user"));
    assert_eq!(value_in(&world, &shop.dir, key), of_the_user);

    // The level of the project is above both of them.
    let section = "[projects.\"~/Projects/shop\"]\nagent = \"pi\"\n";
    world.configure(&[user, section].concat());
    let of_the_project = (Value::from("pi"), Value::from("project"));
    assert_eq!(value_in(&world, &shop.dir, key), of_the_project);

    let rank = "[projects.\"~/Projects/shop\".ranks.worker]\nagent = \"codex-session\"\n";
    world.configure(&[user, section, rank].concat());
    let of_the_rank = (Value::from("codex-session"), Value::from("project"));
    assert_eq!(value_in(&world, &shop.dir, key), of_the_rank);
}

// VERIFIES config:highest-level-wins
#[test]
fn a_star_stands_for_each_text() {
    let world = World::new();
    world.enable_agent("codex", &["codex"], "codex");
    let shop = world.project("shop");
    let agent = |path: &str| {
        world.configure(&format!("[projects.\"{path}\"]\nagent = \"codex\"\n"));
        value_in(&world, &shop.dir, "agents.default").0
    };
    assert_eq!(agent("~/Projects/*"), "codex");
    assert_eq!(agent("~/P*s/s*p"), "codex");
    for path in ["~/*", "~/P*p", "*/shop", "*"] {
        assert_eq!(agent(path), "codex", "{path}");
    }
    for path in ["~/Projects", "*/sho", "~/Projects/shop/*"] {
        assert_eq!(agent(path), "claude", "{path}");
    }
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_path_with_another_start_is_a_mistake_that_names_the_right_ones() {
    let world = World::new();
    let (path, of_a_project) = ("`/` or `~/`", "`/`, `~/`, or `*`");
    for (text, starts) in [
        (
            "[projects.shop.ranks.worker]\nagent = \"codex\"",
            of_a_project,
        ),
        ("[projects.\"~\"]\nagent = \"codex\"", of_a_project),
        ("[places.projects]\nshop = \"three\"", of_a_project),
        ("[general]\nhome = \"x\"", path),
        ("[general]\nhome = \"~\"", path),
        ("[general]\nhome = \"*/x\"", path),
    ] {
        world.configure(text);
        let output = world.user(&["config", "list"]).ends_with(78);
        let _ = output.error_says(&format!("starts with {starts}"));
        let json = world.user(&["doctor", "config", "--json"]).ends_with(78);
        let problems = json.json()["problems"].take();
        assert_eq!(problems.as_array().unwrap().len(), 1, "{text}: {json}");
    }
}

#[test]
fn a_pattern_of_the_watched_files_is_no_path() {
    let world = World::new();
    world.configure("[run]\nwatch = [\"justfile\", \"*.toml\", \"!a/\", \"/b\"]\n");
    let get = world.user(&["config", "get", "run.watch"]).ok();
    let _ = get.says("run.watch=[\"justfile\", \"*.toml\", \"!a/\", \"/b\"]");
}

// VERIFIES config:one-key-shows-every-level
#[test]
fn get_takes_no_key_of_a_section() {
    let world = World::new();
    // The wrong use counts before a mistake in the file.
    for text in ["", "[run]\njobs = 0\n"] {
        world.configure(text);
        for key in [
            "projects.\"~/Projects/shop\".agent",
            "projects.shop",
            "projects.",
        ] {
            let output = world.user(&["config", "get", key]).ends_with(2);
            let _ = output.error_says("agents-army config list --project");
        }
    }
}

/// Run the program in a folder that is gone.
fn in_no_folder(world: &World, words: &str) -> (Option<i32>, String) {
    let script = format!("mkdir gone && cd gone && rm -r ../gone && agents-army {words}");
    let output = Command::new("bash")
        .args(["-c", &script])
        .current_dir(world.path("~/"))
        .env_clear()
        .envs(world.env())
        .output()
        .unwrap();
    let text = [output.stdout, output.stderr].concat();
    (output.status.code(), String::from_utf8(text).unwrap())
}

// VERIFIES program:error-names-the-next-step
#[test]
fn a_folder_that_is_gone_stops_only_what_needs_it() {
    let world = World::new();
    let shop = world.project("shop");
    let (code, text) = in_no_folder(&world, "config list");
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("next: ") && text.contains("--general"),
        "{text}"
    );
    let (code, text) = in_no_folder(&world, "config list --project shop");
    assert_eq!(code, Some(1), "{text}");
    for option in [
        "--general".to_owned(),
        format!("--project {}", shop.dir.display()),
    ] {
        let (code, text) = in_no_folder(&world, &format!("config list {option}"));
        assert_eq!(code, Some(0), "{text}");
    }
}

// VERIFIES program:error-names-the-next-step
#[test]
fn a_service_with_a_wrong_answer_has_a_next_step() {
    let world = World::without_service();
    fs::create_dir_all(world.runtime_dir()).unwrap();
    let listener = UnixListener::bind(world.runtime_dir().join("user.sock")).unwrap();
    let broken = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = BufReader::new(&stream);
        request.read_line(&mut String::new()).unwrap();
        stream.write_all(b"what?\n").unwrap();
    });
    let list = world.user(&["config", "list"]).ends_with(1);
    let _ = list
        .error_says("next: ")
        .error_says("agents-army service run");
    broken.join().unwrap();
}

// VERIFIES config:list-shows-the-values-in-use
#[test]
fn the_list_of_agents_shows_as_one_value() {
    let world = World::new();
    world.write(
        "~/.config/agents-army/config.toml",
        "[agents]\n\n[[agents.list]]\nid = \"one\"\ncommand = [\"env\", \"claude\"]\n\
         profile = \"claude\"\n\n[[agents.list]]\nid = \"pi\"\ncommand = [\"pi\"]\n",
    );
    let words = ["config", "get", "agents.list", "--json"];
    let setting = world.user(&words).ok().json()["settings"][0].take();
    assert_eq!(setting["line"], 3);
    assert_eq!(setting["level"], "user");
    assert_eq!(setting["value"][0]["id"], "one");
    assert_eq!(setting["value"][1]["command"][0], "pi");
    let list = world.user(&["config", "list"]).ok();
    let list = list.says("agents.list=[{ id = \"one\", command = [\"env\", \"claude\"]");
    // The first entry is the default one.
    let _ = list.says("agents.default=\"one\"");
}

// VERIFIES config:mistake-is-found-before-the-start
#[test]
fn a_mistake_in_the_list_of_agents_stops_each_opening() {
    let world = World::new();
    let shop = world.project("shop");
    let one = "[[agents.list]]\nid = \"claude\"\ncommand = [\"claude\"]\n";
    for (more, line, part) in [
        (one, 5, "`claude`"),
        (
            "[[agents.list]]\nid = \"A b\"\ncommand = [\"claude\"]\n",
            5,
            "`id`",
        ),
        (
            "[[agents.list]]\nid = \"one\"\ncommand = [\"claude\"]\n",
            5,
            "`one`",
        ),
        ("[[agents.list]]\nid = \"two\"\n", 4, "`command`"),
    ] {
        world.write("~/.config/agents-army/config.toml", &[one, more].concat());
        let doctor = world.user(&["doctor", "config"]).ends_with(78);
        let place = format!("config.toml:{line}");
        let _ = doctor.says(&place).says(part);
        if part != "`one`" {
            let open = world.user_in(&shop.dir, &["open", "worker"]).ends_with(78);
            let _ = open.error_says(&place);
        }
    }
    let mistakes = [
        "\"/{dir}/run\"",
        "\"{program}\"",
        "\"~/{scratch}/run\"",
        "\"/run{socket_dir}\"",
        "\"claude\", \"a\\u0000b\"",
    ];
    for command in mistakes {
        let entry = format!("[[agents.list]]\nid = \"claude\"\ncommand = [{command}]\n");
        world.write("~/.config/agents-army/config.toml", &entry);
        let doctor = world.user(&["doctor", "config"]).ends_with(78);
        let _ = doctor.says("config.toml:3").says("`command`");
        let open = world.user_in(&shop.dir, &["open", "worker"]).ends_with(78);
        let _ = open.error_says("config.toml:3");
    }
    assert!(world.agents().is_empty());
}

// VERIFIES places:any-terminal-works
#[test]
fn a_terminal_with_no_answer_gives_one_warning_and_no_default() {
    let world = World::new();
    world.script_the_actions();
    let get = |words: &[&str]| world.user(&[&["config", "get", "places.terminal"], words].concat());
    let slow = "while [ -e ~/on-lark-list ]; do sleep 0.05; done\n";
    world.before_the_action("lark-list", slow);
    let output = get(&["--json"]).ok();
    assert_eq!(output.stderr.lines().count(), 1, "{output}");
    let output = output.error_says("`lark`").error_says("10 seconds");
    assert_eq!(output.json()["settings"][0]["value"], Value::Null);
    // Another key asks no terminal.
    let other = world.user(&["config", "get", "run.jobs"]).ok();
    assert_eq!(other.stderr, "");
    world.mend_the_action("lark-list");
    let output = get(&[]).ok().says("\"lark\"");
    assert_eq!(output.stderr, "");
}
