import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { fitsGlance, type HudCardView } from "./card";

const empty: HudCardView = {
  headline: "",
  answer: "",
  talkingPoint: "",
  sourceRef: "",
  confidence: "",
  empty: true,
  offline: false,
  cloudStt: false,
};

export function App() {
  const [card, setCard] = useState<HudCardView>(empty);
  const [status, setStatus] = useState("listening");
  const [line, setLine] = useState("");
  const [note, setNote] = useState("");

  useEffect(() => {
    const unlisten = listen<HudCardView>("hud", (event) => {
      const next = {
        ...event.payload,
        talkingPoint: event.payload.talkingPoint ?? "",
      };
      setCard(next);
      setStatus(next.empty ? "listening" : fitsGlance(next) ? "card" : "clipped");
    });
    return () => {
      unlisten.then((stop) => stop());
    };
  }, []);

  async function sendLine() {
    const text = line.trim();
    if (!text) return;
    setNote("sending");
    try {
      const result = await invoke<string>("submit_line", { text, speaker: "remote" });
      setNote(result);
      setLine("");
    } catch (err) {
      setNote(String(err));
    }
  }

  async function sendMic() {
    setNote("mic");
    try {
      const result = await invoke<string>("transcribe_mic");
      setNote(result);
    } catch (err) {
      setNote(String(err));
    }
  }

  return (
    <main className={card.empty ? "hud idle" : "hud"}>
      <div className="drag" data-tauri-drag-region />
      {card.empty ? (
        <p className="quiet">
          {card.offline
            ? "Offline. Local notes stay here."
            : "Listening. Speak, then press Send mic. Or type their line."}
        </p>
      ) : (
        <article>
          <h1>{card.headline}</h1>
          <p>{card.answer}</p>
          <p className="talk">{card.talkingPoint}</p>
          <footer>
            {card.sourceRef} · {card.confidence}
            {card.cloudStt ? " · cloud stt" : ""}
          </footer>
        </article>
      )}
      <form
        className="intake"
        onSubmit={(event) => {
          event.preventDefault();
          void sendLine();
        }}
      >
        <input
          value={line}
          placeholder="What they just said"
          onChange={(event) => setLine(event.target.value)}
        />
        <button type="submit">Send</button>
        <button type="button" onClick={() => void sendMic()}>
          Send mic
        </button>
      </form>
      <p className="note">{note}</p>
      <span className="sr">{status}</span>
    </main>
  );
}

export async function chooseFolder(path: string) {
  return invoke<string>("set_folder", { path });
}
