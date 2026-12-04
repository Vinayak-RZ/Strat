//! Run a finalised utterance through the rules gate and the prompt builder.
//! Stops before any network call.

use strat_core::gate::RulesGate;
use strat_core::knowledge::{build_snapshot, token_estimate, SourceFile};
use strat_core::reasoning::build_layers;
use strat_core::types::{Speaker, Utterance};

fn main() {
    let text = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Can you deploy this on-prem, and is the security review a risk?".into());
    let speaker = match std::env::args().nth(2).as_deref() {
        Some("user") => Speaker::User,
        _ => Speaker::Remote,
    };
    let mut gate = RulesGate::default();
    let utterance = Utterance {
        turn_id: "t-live".into(),
        speaker,
        text,
        is_partial: false,
        at_ms: 4_200,
        force: false,
    };
    gate.push(utterance, 4_200);
    let decisions = gate.flush(6_200);
    let decision = &decisions[0];
    println!("gate.event={}", decision.event_type);
    println!("gate.priority={}", decision.priority);
    println!("gate.route={:?}", decision.route);
    println!("gate.text={}", decision.merged_text);

    let files = vec![SourceFile {
        relative_path: "security.md".into(),
        text: "Single-tenant VPC deployment is supported. Security sign-off is usually under two weeks.".into(),
        mtime_ms: 1,
        bytes: 90,
    }];
    let snap = build_snapshot(&files, &["md", "txt"]);
    let layers = build_layers(
        &snap.body,
        token_estimate(&snap.body),
        &[],
        &decision.merged_text,
        "remote",
        &decision.event_type,
        "t-live",
        "not-sent",
        false,
    );
    println!("prompt.layer_a_chars={}", layers.layer_a.len());
    println!("prompt.layer_b_chars={}", layers.layer_b.len());
    println!("prompt.layer_c_chars={}", layers.layer_c.len());
    println!("prompt.layer_d={}", layers.layer_d.replace('\n', " | "));
    println!("prompt.cache_ttl={}", layers.ttl);
    println!("stopped_before=claude_http");
}
