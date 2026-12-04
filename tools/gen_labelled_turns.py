"""Write the labelled gate fixture. Texts match the rules the product actually runs."""

from __future__ import annotations

import json
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "crates" / "strat-core" / "fixtures" / "turns.json"

QUESTIONS = [
    "Can you deploy this on-prem for the bank?",
    "What is the security review timeline?",
    "Do you support a single-tenant VPC?",
    "How long does a typical sign-off take?",
    "Is air-gapped Docker an option for us?",
    "Can the data stay in our region?",
    "Who owns the encryption keys?",
    "What happens if the network drops mid-call?",
    "Do you have a SOC2 report we can read?",
    "Is the list price negotiable for 500 seats?",
]

OBJECTIONS = [
    "The security review is a risk for us.",
    "This looks too expensive for the pilot.",
    "I am worried about the deployment timeline.",
    "Legal has a concern about telemetry.",
    "The on-prem story won't work for the bank.",
]

ACKS = ["yeah", "got it", "okay", "makes sense", "uh-huh", "thanks", "sure", "right"]

# Monologue must avoid I'll / I will / we'll / actually / ?.
MONOLOGUE = [
    "I was walking through the agenda.",
    "Let me pull that slide up.",
    "The train was late this morning.",
    "Sharing the screen now.",
    "Moving to the next section of the deck.",
]


def main() -> None:
    rows: list[dict[str, str]] = []
    n = 0

    def add(speaker: str, text: str, label: str, split: str = "main") -> None:
        nonlocal n
        n += 1
        rows.append(
            {
                "id": f"{split[:1]}-{n:03d}",
                "speaker": speaker,
                "text": text,
                "label": label,
                "split": split,
            }
        )

    for i in range(50):
        add("remote", QUESTIONS[i % len(QUESTIONS)].replace("?", f" ({i + 1})?"), "question")
    for i in range(20):
        add("remote", OBJECTIONS[i % len(OBJECTIONS)], "objection")
    for i in range(55):
        add("remote", ACKS[i % len(ACKS)], "ignore")
    for i in range(50):
        add("user", MONOLOGUE[i % len(MONOLOGUE)], "ignore")
    for i in range(25):
        add("user", f"I'll send the brief number {i + 1} after this call.", "commitment")
    for i in range(20):
        add("remote", f"Actually the list price is {20 + i}.", "fact")
    for i in range(15):
        add(
            "user",
            f"The security review is a risk on our side, item {i + 1}.",
            "objection",
            "user_policy",
        )

    main_rows = [r for r in rows if r["split"] == "main"]
    assert len(main_rows) >= 200, len(main_rows)
    OUT.write_text(json.dumps(rows, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {len(rows)} rows ({len(main_rows)} main) to {OUT}")


if __name__ == "__main__":
    main()
