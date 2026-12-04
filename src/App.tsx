import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { LogicalSize } from "@tauri-apps/api/dpi";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { fitsGlance, type HudCardView } from "./card";

type LiveCard = HudCardView & { status: string; working: boolean };

const empty: LiveCard = {
  headline: "",
  answer: "",
  talkingPoint: "",
  sourceRef: "",
  confidence: "",
  empty: true,
  offline: false,
  cloudStt: false,
  status: "",
  working: false,
};

const quiet = [0.16, 0.16, 0.16, 0.16, 0.16];

function isDismissal(status: string) {
  return (
    status === "Not worth sending." ||
    status === "Found a point. Not worth sending." ||
    status === "The decision did not come back." ||
    status === "The request did not come back."
  );
}

export function App() {
  const [card, setCard] = useState<LiveCard>(empty);
  const [past, setPast] = useState<LiveCard[]>([]);
  const [bars, setBars] = useState<number[]>(quiet);
  const [pass, setPass] = useState(false);
  const [paused, setPaused] = useState(false);
  const [glance, setGlance] = useState("listening");
  const shellRef = useRef<HTMLElement>(null);
  const feedRef = useRef<HTMLElement>(null);
  const fitting = useRef(false);
  const manual = useRef(false);

  useEffect(() => {
    let dismissTimer = 0;
    let dismissToken = 0;
    const unlistenHud = listen<LiveCard>("hud", (event) => {
      const next = {
        ...empty,
        ...event.payload,
        talkingPoint: event.payload.talkingPoint ?? "",
        status: event.payload.status ?? "",
        working: Boolean(event.payload.working),
      };
      const token = ++dismissToken;
      window.clearTimeout(dismissTimer);
      if (isDismissal(next.status) && !next.answer) {
        setCard((current) => {
          if (current.answer && !current.working) {
            setPast((items) => [...items, current]);
          }
          return next;
        });
        setGlance("listening");
        dismissTimer = window.setTimeout(() => {
          if (dismissToken !== token) return;
          setCard((current) => (isDismissal(current.status) ? empty : current));
          setGlance("listening");
        }, 1800);
        return;
      }
      setCard((current) => {
        if (next.working && current.answer && !current.working) {
          setPast((items) => [...items, current]);
        }
        return next;
      });
      setGlance(next.empty ? "listening" : fitsGlance(next) ? "card" : "clipped");
    });
    const unlistenLevel = listen<number[]>("level", (event) => {
      if (Array.isArray(event.payload)) setBars(event.payload);
    });
    return () => {
      window.clearTimeout(dismissTimer);
      unlistenHud.then((stop) => stop());
      unlistenLevel.then((stop) => stop());
    };
  }, []);

  const cards = card.answer || card.status || card.talkingPoint ? [...past, card] : past;

  useEffect(() => {
    const header = shellRef.current?.querySelector("header");
    const feed = feedRef.current;
    if (!header || !feed || manual.current) return;
    let content = 0;
    for (const child of feed.children) content += (child as HTMLElement).offsetHeight;
    const height = Math.min(760, Math.max(140, header.offsetHeight + content + 36));
    const win = getCurrentWindow();
    fitting.current = true;
    void (async () => {
      let width = 480;
      try {
        const factor = await win.scaleFactor();
        const size = await win.innerSize();
        width = Math.min(960, Math.max(300, size.width / factor));
      } catch {
        width = 480;
      }
      await win.setSize(new LogicalSize(width, height));
      fitting.current = false;
    })();
  }, [cards.length, card.answer, card.status, card.talkingPoint, card.working]);

  function beginResize(direction: "East" | "West" | "North" | "South" | "SouthEast") {
    manual.current = true;
    void getCurrentWindow().startResizeDragging(direction);
  }

  async function toggleRun() {
    const next = !paused;
    await invoke("set_paused", { paused: next });
    setPaused(next);
    if (next) setBars(quiet);
  }

  async function pin() {
    const next = !pass;
    await getCurrentWindow().setIgnoreCursorEvents(next);
    setPass(next);
  }

  return (
    <main className="shell" ref={shellRef}>
      <header className="top" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <Logo />
          Strat
        </div>
        <div className="rule" />
        <div className="meter" aria-hidden>
          {bars.map((height, index) => (
            <span key={index} style={{ height: `${Math.round(height * 16)}px` }} />
          ))}
        </div>
        <div className={paused ? "listen paused" : "listen"}>
          <i />
          {paused ? "Paused" : card.offline ? "Offline" : "Listening"}
        </div>
        <div className="spacer" data-tauri-drag-region />
        <div className="chrome">
          <button
            className={paused ? "paused" : ""}
            type="button"
            onClick={() => void toggleRun()}
            aria-label={paused ? "Resume" : "Pause"}
          >
            {paused ? <Play /> : <PauseMark />}
          </button>
          <button className={pass ? "pinned" : ""} type="button" onClick={() => void pin()} aria-label="Click through">
            <Pin />
          </button>
          <button type="button" onClick={() => void getCurrentWindow().minimize()} aria-label="Minimize">
            −
          </button>
          <button type="button" onClick={() => void getCurrentWindow().close()} aria-label="Close">
            ×
          </button>
        </div>
      </header>
      <section className="feed" ref={feedRef}>
        {cards.length === 0 ? (
          <p className="waiting">Waiting for a point worth answering.</p>
        ) : null}
        {cards.map((item, index) => (
          <article key={`${item.sourceRef}-${index}`}>
            {item.status ? (
              <div className="row status">
                <Spark />
                <span>{item.status}</span>
                {item.working ? <i className="spin" /> : null}
              </div>
            ) : null}
            {item.answer ? (
              <div className="row answer">
                <Bolt />
                <span>
                  {item.answer}
                  {item.working ? <i className="caret" /> : null}
                </span>
              </div>
            ) : null}
            {item.talkingPoint && !item.working ? (
              <div className="row">
                <ListIcon />
                <span>Follow up: {item.talkingPoint}</span>
              </div>
            ) : null}
          </article>
        ))}
      </section>
      <span className="sr">{glance}</span>
      <div className="grip e" onPointerDown={() => beginResize("East")} />
      <div className="grip s" onPointerDown={() => beginResize("South")} />
      <div className="grip se" onPointerDown={() => beginResize("SouthEast")} />
      <div className="grip w" onPointerDown={() => beginResize("West")} />
      <div className="grip n" onPointerDown={() => beginResize("North")} />
    </main>
  );
}

function Logo() {
  return (
    <svg width="18" height="18" viewBox="0 0 18 18" fill="none" aria-hidden>
      <path d="M3 12.5 9 15.5 15 12.5" stroke="#5c6b7a" strokeWidth="1.6" strokeLinecap="round" />
      <path d="M3 9 9 12 15 9" stroke="#5c6b7a" strokeWidth="1.6" strokeLinecap="round" />
      <path d="M3 5.5 9 8.5 15 5.5 9 2.5 3 5.5Z" stroke="#5c6b7a" strokeWidth="1.6" strokeLinejoin="round" />
    </svg>
  );
}

function PauseMark() {
  return (
    <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden>
      <path d="M4.2 2.4v9.2M9.8 2.4v9.2" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </svg>
  );
}

function Play() {
  return (
    <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden>
      <path d="M4.2 2.6v8.8L11.2 7 4.2 2.6Z" fill="currentColor" />
    </svg>
  );
}

function Pin() {
  return (
    <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden>
      <path d="M8.2 1.8 12.2 5.8 8.7 6.6 7.4 10.8 3.2 6.6 7.4 5.3 8.2 1.8Z" stroke="currentColor" strokeWidth="1.3" strokeLinejoin="round" />
      <path d="M5.2 8.8 2.4 11.6" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" />
    </svg>
  );
}

function Spark() {
  return (
    <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden>
      <path d="M7 1.2 8.1 5.2 12.2 6.2 8.1 7.3 7 11.4 5.9 7.3 1.8 6.2 5.9 5.2 7 1.2Z" stroke="#8b95a1" strokeWidth="1.2" strokeLinejoin="round" />
    </svg>
  );
}

function Bolt() {
  return (
    <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden>
      <path d="M8 1.2 3.4 7.6h3.1L5.6 12.8 10.6 6.2H7.4L8 1.2Z" fill="#3f9a55" />
    </svg>
  );
}

function ListIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden>
      <path d="M2 3.5h10M2 7h10M2 10.5h7" stroke="#8b95a1" strokeWidth="1.3" strokeLinecap="round" />
    </svg>
  );
}

export async function chooseFolder(path: string) {
  return invoke<string>("set_folder", { path });
}
