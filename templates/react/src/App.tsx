import { useEffect, useState } from "react";
import {
  PLACEHOLDER,
  applyFontFamily,
  watchNow,
  type NowPlaying,
} from "./lib/smtc2web";

function App() {
  const [now, setNow] = useState<NowPlaying | null>(null);

  // watchNow 返回取消订阅函数，组件卸载时记得调用。
  useEffect(
    () =>
      watchNow((data) => {
        setNow(data);
        if (data) applyFontFamily(data.font_family);
      }),
    [],
  );

  return (
    <main className="card">
      <div className="cover">
        {now?.album_art ? (
          <img src={now.album_art} alt="专辑封面" />
        ) : (
          <div className="cover-fallback">♪</div>
        )}
      </div>

      <section className="info">
        <h1 className="title">{now?.title || "等待播放"}</h1>
        <p className="artist">{now?.artist || PLACEHOLDER}</p>
        <p className="album">{now?.album || PLACEHOLDER}</p>

        <div className="progress">
          <span className="time">{now?.position || "0:00"}</span>
          <div className="track">
            <div className="bar" style={{ width: `${now?.pct ?? 0}%` }} />
          </div>
          <span className="time">{now?.duration || "0:00"}</span>
        </div>
      </section>
    </main>
  );
}

export default App;
