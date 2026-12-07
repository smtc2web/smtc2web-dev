"use client";

import { useEffect, useState } from "react";
import {
  PLACEHOLDER,
  applyFontFamily,
  watchNow,
  type NowPlaying,
} from "@/src/lib/smtc2web";

// 注意：smtc2web 会热重载主题页面（切换主题时通过 SSE 刷新），
// 但不会重启 Next 开发服务器——这里是一个普通客户端组件即可。
export default function Home() {
  const [now, setNow] = useState<NowPlaying | null>(null);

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
