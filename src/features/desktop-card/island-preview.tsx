import { useEffect, useRef, useState } from "react";
import { AudioLines, Music2, Pause } from "lucide-react";
import { native } from "../spectrum/bridge";
import { useCardCover } from "./card-presentation";
import { CardTransport } from "./card-transport";
import { isFreshObservation, maxObservationAge, type NowPlaying } from "./use-now-playing";
import "./island-preview.css";

// Use the same validity window as the native island, even if polling stops.
function useIslandTrack(info?: NowPlaying) {
  const [expired, expire] = useState(0);
  const updated = info?.updated;
  useEffect(() => {
    if (!updated || !isFreshObservation(updated)) return;
    const timer = window.setTimeout(() => expire(updated), updated + maxObservationAge + 1 - Date.now());
    return () => window.clearTimeout(timer);
  }, [updated]);
  if (!info?.title.trim() || !info.trackId?.trim() || !info.processId ||
      !info.playbackAvailable || info.issue != null || !updated || updated === expired) return null;
  return isFreshObservation(updated) ? info : null;
}

function IslandFace({ info, expanded, disabled, demo, toggle }: {
  info: NowPlaying;
  expanded: boolean;
  disabled: boolean;
  demo?: boolean;
  toggle?: () => void;
}) {
  const cover = useCardCover(info);
  const caption = info.artist || (info.source !== info.title ? info.source : "");
  const content = (
    <>
      <span className="island-cover">
        {cover ? <img alt="" src={cover} draggable={false} /> : <Music2 aria-hidden="true" />}
      </span>
      <span className="island-track">
        <strong title={info.title}>{info.title}</strong>
        {caption && <span title={caption} aria-hidden={!expanded}>{caption}</span>}
      </span>
      {info.playing
        ? <AudioLines className="island-playing" size={18} aria-label="播放中" />
        : <Pause size={14} aria-label="已暂停" />}
    </>
  );
  return (
    <>
      {toggle ? (
        <button type="button" className="island-summary" aria-expanded={expanded}
          aria-label={`${expanded ? "收起" : "展开"}灵动岛，${info.title}`}
          onClick={toggle}>{content}</button>
      ) : (
        <div className="island-summary">{content}</div>
      )}
      <div inert={!expanded} aria-hidden={!expanded}>
        <CardTransport info={info} disabled={disabled} demo={demo} />
      </div>
    </>
  );
}

export function IslandInspector({ info, enabled, disabled, demo }: {
  info?: NowPlaying;
  enabled: boolean;
  disabled: boolean;
  demo: boolean;
}) {
  const track = useIslandTrack(info);
  return (
    <section className="island-inspector" aria-label="灵动岛预览">
      <h3>主屏幕顶部</h3>
      {enabled && track ? (
        <div className="island-surface" data-expanded="true">
          <IslandFace info={track} expanded disabled={disabled} demo={demo} />
        </div>
      ) : (
        <div className="island-idle" role="status">
          <span><Music2 size={15} aria-hidden="true" />{enabled ? "等待曲目" : "已关闭"}</span>
          {enabled && <p>{info?.issue || (native
            ? "播放歌曲后，灵动岛会自动显示。"
            : "浏览器预览无法读取桌面播放器。")}</p>}
        </div>
      )}
    </section>
  );
}

export function IslandPreview({ info, scale, interactive, demo }: {
  info?: NowPlaying;
  scale: number;
  interactive: boolean;
  demo: boolean;
}) {
  const track = useIslandTrack(info);
  const [expanded, setExpanded] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  const change = (next: boolean) => {
    window.clearTimeout(timer.current);
    setExpanded(next);
  };
  const hover = (layer: HTMLElement, next: boolean) => {
    window.clearTimeout(timer.current);
    if (!interactive || next === expanded || (!next && layer.querySelector(":focus-visible"))) return;
    // Only dwell at rest. Reversing an active CSS transition preserves the
    // current size and shortens the return trip to the remaining distance.
    const moving = layer.getAnimations().some((animation) =>
      animation instanceof CSSTransition && animation.transitionProperty === "--ss-island-open");
    if (moving) setExpanded(next);
    else timer.current = window.setTimeout(() => setExpanded(next), next ? 100 : 120);
  };
  useEffect(() => {
    if (!interactive || !track || !scale) setExpanded(false);
    return () => window.clearTimeout(timer.current);
  }, [interactive, !!track, !!scale]);
  if (!track || !scale) return null;
  return (
    <div className="island-surface island-layer" data-expanded={expanded}
      inert={!interactive}
      style={{ top: 8 * scale, transform: `translateX(-50%) scale(${scale})` }}
      onPointerEnter={(event) => {
        if (event.pointerType === "mouse") hover(event.currentTarget, true);
      }}
      onPointerLeave={(event) => {
        if (event.pointerType === "mouse") hover(event.currentTarget, false);
      }}
      onPointerDownCapture={() => window.clearTimeout(timer.current)}
      onFocusCapture={(event) => {
        if (event.target.matches(":focus-visible")) window.clearTimeout(timer.current);
      }}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) change(false);
      }}
      onKeyDownCapture={(event) => {
        if (event.key === "Escape" && expanded) {
          event.preventDefault();
          event.stopPropagation();
          event.currentTarget.querySelector<HTMLButtonElement>(".island-summary")?.focus();
          change(false);
        }
      }}
    >
      <IslandFace info={track} expanded={expanded} disabled={!interactive} demo={demo}
        toggle={() => change(!expanded)} />
    </div>
  );
}
