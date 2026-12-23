/**
 * smtc2web 主题 API 客户端（SSE 主题）
 *
 * 由 `smtc2web-dev init --type sse` 生成。主题从 smtc2web 的本地 HTTP 服务读取
 * "正在播放"的信息，本文件把它们封装成几行可直接使用的代码。
 *
 * 三条使用约定（也是与 `smtc2web-dev` 预览服务器的约定）：
 *
 * 1. 实时推送接口是 `GET /api/now/stream`（SSE `now` 事件，data 与 `/api/now`
 *    相同，返回下面的 `NowPlaying` 结构）；`GET /api/now` 作为快照/旧版回退接口保留。
 *    `smtc2web-dev` 与正版 smtc2web 都实现了这些接口，因此开发预览与最终
 *    上线看到的数据完全一致。
 * 2. 请求一律使用**相对路径**（如 `"/api/now"`、`"/api/now/stream"`）。浏览器源
 *    最终会从 `http://localhost:3030` 加载页面，相对路径天然指向正确的主机；
 *    硬编码完整地址会让开发预览与正式环境互相冲突。
 * 3. 上层框架（Vite 等）自带的开发服务器运行在另一个端口上，页面里的
 *    请求会先发给 `smtc2web-dev`，再由它反向代理到框架 dev server 并注入
 *    `/api/now` 与 `/api/now/stream`，所以上面两条在 `--dev` 模式下同样成立。
 */

/** `/api/now` 返回的"正在播放"信息。 */
export interface NowPlaying {
  /** 歌曲标题 */
  title: string;
  /** 艺术家 */
  artist: string;
  /** 专辑名 */
  album: string;
  /**
   * 专辑封面。
   *
   * 正版 smtc2web 返回的格式是 `data:<mime>;base64,<数据>`
   * （`smtc2web-dev` 的演示数据同样如此），可以直接作为 `<img src>`。
   * 没有封面时为 `null`。
   */
  album_art: string | null;
  /** 播放进度，`mm:ss`，未知时为 `null` */
  position: string | null;
  /** 总时长，`mm:ss`，未知时为 `null` */
  duration: string | null;
  /** 播放进度百分比（0–100），未知时为 `null` */
  pct: number | null;
  /** 是否正在播放 */
  is_playing: boolean;
  /** 数据最后一次更新的 Unix 时间戳（秒） */
  last_update: number;
  /**
   * 用户在 smtc2web 设置中选择的字体。
   *
   * 这是一个 CSS `font-family` 值，推荐直接应用到根元素：
   * `document.documentElement.style.setProperty("--smtc-font-family", font_family)`。
   * 用户没有设置时为空字符串。
   */
  font_family: string;
}

const NOW_ENDPOINT = "/api/now";
const NOW_STREAM_ENDPOINT = "/api/now/stream";

/** 正在播放时的高频轮询间隔（毫秒），仅在回退轮询时使用。 */
const PLAYING_INTERVAL = 200;
/** 暂停或没有媒体时的低频轮询间隔（毫秒），仅在回退轮询时使用。 */
const IDLE_INTERVAL = 1000;
/** 出错后的重试间隔（毫秒）。 */
const RETRY_INTERVAL = 1000;

/** 把接口返回的原始对象规范化为 `NowPlaying`；无媒体时返回 `null`。 */
function normalizeNow(data: unknown): NowPlaying | null {
  // smtc2web 在没有任何媒体会话时返回一个所有字段都是默认值的对象，
  // 用 `title`、`artist` 与 `is_playing` 是否为空来判断"有没有在播放"。
  if (!data || typeof data !== "object") return null;
  const now = data as Partial<NowPlaying>;
  if (!now.title && !now.artist && !now.is_playing) return null;
  return now as NowPlaying;
}

/**
 * 拉取一次当前播放信息。
 *
 * 取得 `null` 表示暂时没有可播放的媒体，或者 smtc2web 尚未启动。
 */
export async function fetchNow(): Promise<NowPlaying | null> {
  try {
    const res = await fetch(NOW_ENDPOINT, { cache: "no-store" });
    if (!res.ok) return null;
    const data: unknown = await res.json();
    return normalizeNow(data);
  } catch {
    // 请求失败（例如 smtc2web 没启动）不应让预览页面白屏，交给调用方重试。
    return null;
  }
}

/**
 * 持续订阅播放信息，返回取消订阅函数。
 *
 * 优先通过 `GET /api/now/stream`（SSE `now` 事件）接收实时推送；
 * 连接到旧版 smtc2web（没有该端点）时自动回退到 `/api/now` 轮询。
 * 数据没有变化时不会触发回调，可以直接在里面做渲染 / 写 DOM。
 */
export function watchNow(
  onChange: (now: NowPlaying | null) => void,
): () => void {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let source: EventSource | undefined;
  let polling = false;
  let lastKey = "";

  const emit = (now: NowPlaying | null) => {
    const key = JSON.stringify(now);
    if (key === lastKey) return;
    lastKey = key;
    onChange(now);
  };

  const poll = async () => {
    if (stopped) return;
    const now = await fetchNow();
    emit(now);
    if (stopped) return;
    let delay = now?.is_playing ? PLAYING_INTERVAL : IDLE_INTERVAL;
    if (now === null) delay = RETRY_INTERVAL;
    timer = setTimeout(poll, delay);
  };

  const startPolling = () => {
    if (stopped || polling) return;
    polling = true;
    source?.close();
    source = undefined;
    void poll();
  };

  if (typeof EventSource === "undefined") {
    startPolling();
  } else {
    const es = new EventSource(NOW_STREAM_ENDPOINT);
    source = es;
    es.addEventListener("now", (event) => {
      try {
        const data: unknown = JSON.parse((event as MessageEvent).data);
        emit(normalizeNow(data));
      } catch {
        // 忽略无法解析的事件，等待下一次推送。
      }
    });
    es.onerror = () => {
      if (stopped || source !== es) return;
      // CONNECTING 时浏览器会自动重连；CLOSED 表示端点不可用（旧版
      // smtc2web 没有该端点）或连接被关闭，此时降级为旧轮询。
      if (es.readyState === EventSource.CLOSED) {
        startPolling();
      }
    };
  }

  return () => {
    stopped = true;
    source?.close();
    source = undefined;
    if (timer !== undefined) clearTimeout(timer);
  };
}

/**
 * 把用户设置的字体应用到 CSS 变量 `--smtc-font-family`。
 *
 * 主题样式里用 `font-family: var(--smtc-font-family, <回退字体>);` 即可。
 */
export function applyFontFamily(fontFamily: string): void {
  if (typeof document === "undefined" || !fontFamily) return;
  document.documentElement.style.setProperty(
    "--smtc-font-family",
    fontFamily,
  );
}

/** 没有数据时显示的占位符。 */
export const PLACEHOLDER = "—";
