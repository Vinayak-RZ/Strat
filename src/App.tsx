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

  return (
    <main className={card.empty ? "hud idle" : "hud"}>
      <div className="drag" data-tauri-drag-region />
      {card.empty ? (
        <p className="quiet">
          {card.offline
            ? "Offline. Local notes stay here."
            : "Listening."}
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
      <span className="sr">{status}</span>
    </main>
  );
}

export async function chooseFolder(path: string) {
  return invoke<string>("set_folder", { path });
}
