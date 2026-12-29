//! Gives an AI program on this computer the Millroom MCP server. Only on the user's click, and only that one entry: the
//! rest of the program's settings stays as it is, and the file as it was is kept beside it.
use crate::app::App;
use crate::os::{data_folder, home_folder};
use crate::util::{mkdirs, read_text, rename, write};
use millroom_model::machine;
use millroom_py::{dumps_as, json::INDENT, loads, value, Res};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const NAME: &str = "millroom";
const KEPT: &str = "before-millroom";

/// Where the page is, written by the app when it starts: its port can differ from time to time.
pub const OPEN_AT: &str = "out/open-at";

/// The program that stays in one place when the downloaded one is moved or replaced.
pub fn program(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) { "bin/millroom.exe" } else { "bin/millroom" })
}

struct Client {
    id: &'static str,
    name: &'static str,
    /// Settings files, one for each way the program can be installed. Empty: the program is not on this computer.
    files: Vec<PathBuf>,
}

/// Looks only at whether the programs' folders exist.
fn clients(home: &Path, config: &Path, local: &Path) -> Vec<Client> {
    let there = |folder: PathBuf, file: &str| folder.is_dir().then(|| folder.join(file));
    let mut claude: Vec<PathBuf> = there(config.join("Claude"), "claude_desktop_config.json").into_iter().collect();
    // From the Microsoft Store the program sees its own copy of the settings folder.
    for row in std::fs::read_dir(local.join("Packages")).into_iter().flatten().flatten() {
        if row.file_name().to_string_lossy().starts_with("Claude_") {
            claude.extend(there(row.path().join("LocalCache/Roaming/Claude"), "claude_desktop_config.json"));
        }
    }
    vec![
        Client { id: "claude-desktop", name: "Claude app", files: claude },
        Client { id: "cursor", name: "Cursor", files: there(home.join(".cursor"), "mcp.json").into_iter().collect() },
        Client { id: "codex", name: "Codex", files: there(home.join(".codex"), "config.toml").into_iter().collect() },
    ]
}

fn here() -> Res<Vec<Client>> {
    let home = home_folder().ok_or("The home folder of this user was not found")?;
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let config = if cfg!(windows) {
        var("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming"))
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
    };
    let local = var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData/Local"));
    Ok(clients(&home, &config, &local))
}

/// The settings of a program, or an empty table when there are none yet.
fn settings(file: &Path) -> Res<Value> {
    let text = if file.is_file() { read_text(file)? } else { String::new() };
    let now = if text.trim().is_empty() { json!({}) } else { loads(text.as_bytes()).unwrap_or(Value::Null) };
    let plain = now.is_object() && now.get("mcpServers").is_none_or(Value::is_object);
    if plain { Ok(now) } else { value(format!("{} is not plain JSON, so it was left alone. Use the text below instead.", file.display())) }
}

fn toml_text(text: &str) -> String {
    // The escapes of JSON are valid in a TOML string too.
    json!(text).to_string()
}

fn toml_entry(command: &Value) -> String {
    let args: Vec<String> = command["args"].as_array().into_iter().flatten().filter_map(Value::as_str).map(toml_text).collect();
    let mut out = format!(
        "[mcp_servers.{NAME}]\ncommand = {}\nargs = [{}]\n",
        toml_text(command["command"].as_str().unwrap_or("")),
        args.join(", ")
    );
    let env = command["env"].as_object().filter(|e| !e.is_empty());
    for (i, (key, v)) in env.into_iter().flatten().enumerate() {
        out += if i == 0 { "\n[mcp_servers.millroom.env]\n" } else { "" };
        out += &format!("{key} = {}\n", toml_text(v.as_str().unwrap_or("")));
    }
    out
}

fn has_toml(text: &str) -> bool {
    text.lines().any(|l| {
        let l: String = l.chars().filter(|c| !c.is_whitespace() && *c != '"' && *c != '\'').collect();
        l.starts_with("[mcp_servers.millroom]") || l.starts_with("[mcp_servers.millroom.") || l.starts_with("mcp_servers.millroom")
    })
}

/// The entry is there and starts this very command.
fn is_added(file: &Path, command: &Value) -> bool {
    if file.extension().is_some_and(|e| e == "toml") {
        return read_text(file).is_ok_and(|t| t.replace("\r\n", "\n").contains(&toml_entry(command)));
    }
    settings(file).is_ok_and(|s| s["mcpServers"][NAME] == *command)
}

fn add(file: &Path, command: &Value) -> Res<()> {
    // A link to a file elsewhere stays a link.
    let file = &std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let new = if file.extension().is_some_and(|e| e == "toml") {
        let old = if file.is_file() { read_text(file)? } else { String::new() };
        if has_toml(&old) {
            return value(format!("{} has another entry for Millroom already. Change it to the text below.", file.display()));
        }
        let gap = if old.is_empty() || old.ends_with("\n\n") { "" } else if old.ends_with('\n') { "\n" } else { "\n\n" };
        format!("{old}{gap}{}", toml_entry(command))
    } else {
        let mut all = settings(file)?;
        all["mcpServers"][NAME] = command.clone();
        dumps_as(&all, INDENT) + "\n"
    };
    let beside = |end: &str| {
        let mut name = file.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{end}"));
        file.with_file_name(name)
    };
    if file.is_file() && !beside(KEPT).exists() {
        std::fs::copy(file, beside(KEPT)).map_err(|e| millroom_py::os_error(&e, file))?;
    }
    let ready = beside("millroom-new");
    write(&ready, new)?;
    if let Ok(now) = file.metadata() {
        let _ = std::fs::set_permissions(&ready, now.permissions());
    }
    rename(&ready, file)
}

impl App {
    /// What an AI program on this computer runs to get the MCP server.
    fn mcp_command(&self) -> Value {
        // In a container: the command that reaches into it, set by the image.
        if let Ok(line) = std::env::var("MILLROOM_MCP_COMMAND") {
            let words: Vec<&str> = line.split_whitespace().collect();
            if let Some((first, rest)) = words.split_first() {
                return json!({"command": first, "args": rest});
            }
        }
        let mut out = json!({"command": program(&self.root), "args": ["mcp"]});
        if data_folder().as_ref() != Some(&self.root) {
            out["env"] = json!({"MILLROOM_HOME": self.root});
        }
        out
    }

    /// `/api/connect`: the AI programs on this computer. With `client`, adds Millroom to that one.
    pub fn connect(&self, data: Option<&Value>) -> Res<Value> {
        let command = self.mcp_command();
        let own = self.on_this_computer.load(std::sync::atomic::Ordering::Relaxed);
        if let Some(data) = data {
            if !own {
                return value("Only the app on your own computer can do this. Use the text on the page instead.");
            }
            let Some(client) = here()?.into_iter().find(|c| data["client"] == c.id) else { return value("Unknown client") };
            if client.files.is_empty() {
                return value(format!("{} was not found on this computer", client.name));
            }
            for file in client.files.iter().filter(|f| !is_added(f, &command)) {
                add(file, &command)?;
            }
        }
        let rows: Vec<Value> = if own { here()? } else { Vec::new() }
            .iter()
            .map(|c| {
                let added = !c.files.is_empty() && c.files.iter().all(|f| is_added(f, &command));
                json!({"id": c.id, "name": c.name, "found": !c.files.is_empty(), "added": added, "file": c.files.first()})
            })
            .collect();
        let known = machine::is_installed(&self.root);
        Ok(json!({"own_computer": own, "command": if known { command } else { Value::Null }, "clients": rows}))
    }

    /// Written at every start, for the MCP servers that the AI programs run.
    pub fn say_where(&self, url: &str) -> Res<()> {
        mkdirs(&self.root.join("out"))?;
        write(&self.root.join(OPEN_AT), url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_one_entry_and_keeps_the_rest() {
        let base = std::env::temp_dir().join(format!("millroom-agents-{}", std::process::id()));
        let (home, config, local) = (base.join("home"), base.join("config"), base.join("local"));
        for folder in [home.join(".codex"), config.join("Claude"), local.join("Packages/Claude_x/LocalCache/Roaming/Claude")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let found = clients(&home, &config, &local);
        assert_eq!(found.iter().map(|c| c.files.len()).collect::<Vec<_>>(), [2, 0, 1]);
        let command = json!({"command": "C:\\Users\\Å b\\millroom.exe", "args": ["mcp"], "env": {"MILLROOM_HOME": "/x y"}});

        let file = &found[0].files[0];
        std::fs::write(file, r#"{"theme": "dark", "mcpServers": {"other": {"command": "x"}}}"#).unwrap();
        assert!(!is_added(file, &command));
        add(file, &command).unwrap();
        assert!(is_added(file, &command));
        let now = settings(file).unwrap();
        assert_eq!((&now["theme"], &now["mcpServers"]["other"]["command"]), (&json!("dark"), &json!("x")));
        assert!(read_text(&file.with_file_name("claude_desktop_config.json.before-millroom")).unwrap().contains("theme"));
        // A new file, and one with comments that must stay as it is.
        add(&found[0].files[1], &command).unwrap();
        assert!(is_added(&found[0].files[1], &command));
        std::fs::write(file, "// mine\n{}").unwrap();
        assert!(add(file, &command).is_err());
        assert_eq!(read_text(file).unwrap(), "// mine\n{}");

        let file = &found[2].files[0];
        std::fs::write(file, "model = \"m\"\n\n[mcp_servers.other]\ncommand = \"x\"").unwrap();
        add(file, &command).unwrap();
        let text = read_text(file).unwrap();
        assert!(text.starts_with("model = \"m\"\n\n[mcp_servers.other]\ncommand = \"x\"\n\n[mcp_servers.millroom]\ncommand = \"C:\\\\"));
        assert!(is_added(file, &command));
        assert!(add(file, &json!({"command": "y", "args": []})).is_err());
        assert_eq!(read_text(file).unwrap(), text);
        let _ = std::fs::remove_dir_all(&base);
    }
}
