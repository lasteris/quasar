use quasar::cli::{AgentEvent, AgentHandle, LaunchConfig, Update};
use std::{path::PathBuf, time::Duration};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mut agent = AgentHandle::spawn(LaunchConfig {
        executable: PathBuf::from(&args[1]),
        arguments: vec![],
        cwd: PathBuf::from(&args[3]),
        folders: vec![PathBuf::from(&args[3])],
        session_id: None,
        ssh_host: None,
        model: None,
        mode: "review".into(),
        hook_executable: PathBuf::from(&args[2]),
        hook_dir: None,
        deepseek_api_key: String::new(),
        deepseek_base_url: String::new(),
        kimi_api_key: String::new(),
        kimi_base_url: String::new(),
        glm_api_key: String::new(),
        glm_base_url: String::new(),
        openai_api_key: String::new(),
        openai_base_url: String::new(),
        history: vec![],
    });
    let mut configured = false;
    let mut sent = false;
    loop {
        match agent
            .events
            .recv_timeout(Duration::from_secs(110))
            .expect("event timeout")
        {
            AgentEvent::Config(config) => {
                println!("catalog/config ready: {} controls", config.len());
                if !configured {
                    configured = true;
                    agent.configure(
                        "model".into(),
                        args.get(4)
                            .cloned()
                            .unwrap_or_else(|| "gemini-4-hydrogen".into()),
                    );
                } else if !sent {
                    sent = true;
                    agent.prompt("Run exactly the command echo QUASAR_BRIDGE_OK once, then report its output. Do not write files or execute any other command.".into()).unwrap();
                }
            }
            AgentEvent::Ready { session_id, .. } => {
                println!("session ready {session_id}");
                agent.session_persisted(session_id);
            }
            AgentEvent::Permission(p) => {
                let allow = p.title == "run_command"
                    && p.raw_input["CommandLine"] == "echo QUASAR_BRIDGE_OK";
                println!("permission: {}, allow={allow}", p.title);
                agent.answer_permission(
                    p.id,
                    Some(if allow { "allow_once" } else { "reject_once" }.into()),
                );
            }
            AgentEvent::Update(Update::Text(t)) => print!("{t}"),
            AgentEvent::Completed(r) => {
                println!("\ncompleted: {r}");
                break;
            }
            AgentEvent::Error(e) => {
                eprintln!("error: {e}");
                agent.shutdown();
                std::process::exit(1)
            }
            AgentEvent::Closed => break,
            _ => {}
        }
    }
    agent.shutdown();
}
