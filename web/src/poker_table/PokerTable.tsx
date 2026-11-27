import { useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import { api, gamePath, requestId } from "./protocol";
import type { Action, ActionSpec, Admission, GameConfig, GameView, HandSettled, HandSettlement, PlayerEvent, Seat, ServerMessage } from "./protocol";

const labels: Record<Action["type"], string> = {
  FOLD: "弃牌", CHECK: "过牌", CALL: "跟注", ALL_IN: "全下", BET_TO: "下注至", RAISE_TO: "加注至",
};
const streets = { preflop: "翻牌前", flop: "翻牌", turn: "转牌", river: "河牌", showdown: "摊牌" };
const suits: Record<string, string> = { s: "♠", h: "♥", d: "♦", c: "♣" };
const chips = (amount: number) => amount.toLocaleString("zh-CN");
const signedChips = (amount: number) => amount > 0 ? "+" + chips(amount) : chips(amount);
const balanceColor = (amount: number) => amount < 0 ? "ledger-negative" : amount > 0 ? "ledger-positive" : "";
const handNames = ["高牌", "一对", "两对", "三条", "顺子", "同花", "葫芦", "四条", "同花顺"];
const currentRoom = () => new URLSearchParams(location.search).get("game") ?? "";
const storageKey = (id: string) => "poker-seat/" + id;
const finished = (view: GameView) => view.status === "finished" || view.status === "interrupted";

function savedSeat(id: string): Admission | null {
  try { return JSON.parse(sessionStorage.getItem(storageKey(id)) ?? "null") as Admission | null; }
  catch { return null; }
}

function seatLabel(view: GameView, seat: number) {
  if (view.seat_id === seat) return "你";
  return view.players.find((player) => player.seat_id === seat)?.kind === "bot"
    ? "机器人 " + (seat + 1) : "玩家 " + (seat + 1);
}

function Card({ code, small = false }: { code?: string; small?: boolean }) {
  const suit = code ? suits[code[1]] : "";
  const rank = code?.[0] === "T" ? "10" : code?.[0];
  return <span className={"card" + (small ? " mini" : "") + (!code ? " back" : /[hd]$/.test(code) ? " red" : "")}
    aria-label={code ? rank + suit : "牌背"}>
    {code ? <><b>{rank}</b><span>{suit}</span></> : "♠"}
  </span>;
}

function SeatPanel({ seat, view }: { seat: Seat; view: GameView }) {
  const game = view.game!;
  const ownSeat = seat.seat === view.seat_id;
  const acting = game.actor === seat.seat;
  const tags = [[game.button, "D"], [game.small_blind, "SB"], [game.big_blind, "BB"]] as const;
  const showBet = !game.settlement && view.status !== "finished" && seat.start_stack > 0;
  const status = seat.folded ? "已弃牌" : seat.rank ? "第 " + seat.rank + " 名" : seat.all_in ? "全下" : "";
  return <div className="seat-spot">
    <article className={"seat" + (ownSeat ? " seat-own" : "") + (acting ? " acting" : "") + (seat.folded ? " folded" : "") + (seat.rank && seat.rank > 1 ? " eliminated" : "")}>
      <div className="seat-name">
        {tags.filter(([id]) => id === seat.seat).map(([, label]) => <span className="position" key={label}>{label}</span>)}
        <span className="seat-label">{seatLabel(view, seat.seat)}</span>
      </div>
      <div className="seat-cards">
        {!seat.folded && seat.hole_cards
          ? seat.hole_cards.map((code) => <Card key={code} code={code} small={!ownSeat} />)
          : seat.start_stack > 0 && <><Card small={!ownSeat} /><Card small={!ownSeat} /></>}
      </div>
      <strong className="seat-stack">{chips(seat.stack)}</strong>
    </article>
    <div className="seat-caption">
      {showBet && <span>本轮 <strong>{chips(seat.street_paid)}</strong></span>}
      {status && <span>{status}</span>}
    </div>
  </div>;
}

function ShowdownPanel({ result, view, winners }: { result: HandSettlement; view: GameView; winners: string }) {
  return <section className="showdown-panel" aria-labelledby="showdown-title">
    <h2 id="showdown-title">牌力排名</h2>
    {result.showdown.length ? <ul>{result.showdown.map(({ seat, place, best_hand }) => {
      const { category, tiebreak } = best_hand.rank;
      const handName = category === 8 && tiebreak[0] === 14 ? "皇家同花顺" : handNames[category];
      const tied = result.showdown.some((other) => other.seat !== seat && other.place === place);
      return <li key={seat}>
        <div className="showdown-seat"><span>{tied ? "并列 " : ""}第 {place} 名</span><strong>{seatLabel(view, seat)}</strong></div>
        <div className="showdown-combo">
          <span>{handName}</span>
          <div className="showdown-cards">{best_hand.cards.map((code) => <Card key={code} code={code} small />)}</div>
        </div>
      </li>;
    })}</ul> : <p>{winners}直接获胜 · 未摊牌</p>}
  </section>;
}

function ActionBar({ specs, locked, chipUnit, onAction }: { specs: ActionSpec[]; locked: boolean; chipUnit: number; onAction: (action: Action) => void }) {
  const raise = specs.find((spec) => "min_to" in spec);
  const allIn = specs.find((spec) => spec.type === "ALL_IN");
  const [target, setTarget] = useState(raise ? String(raise.min_to) : "");
  const amount = Number(target);
  const valid = raise && Number.isInteger(amount) && amount >= raise.min_to && amount <= raise.max_to;
  return <div className="actions">
    {specs.map((spec) => "min_to" in spec || spec.type === "ALL_IN" ? null :
      <button key={spec.type} disabled={locked} onClick={() => onAction({ type: spec.type })}>
        {labels[spec.type]}{"amount" in spec ? " " + chips(spec.amount) : ""}
      </button>)}
    {raise && <form className="raise" onSubmit={(event) => { event.preventDefault(); if (valid && !locked) onAction({ type: raise.type, amount }); }}>
      <button type="submit" className="primary" disabled={locked || !valid}>{labels[raise.type]}</button>
      <input type="number" aria-label="目标筹码" value={target} onChange={(event) => setTarget(event.target.value)}
        min={raise.min_to} max={raise.max_to} step={chipUnit} disabled={locked} />
    </form>}
    {allIn && "amount" in allIn && <button className="outline-gold" disabled={locked} onClick={() => onAction({ type: "ALL_IN" })}>
      All-in {chips(allIn.amount)}
    </button>}
  </div>;
}

export function PokerTable() {
  const [room, setRoom] = useState(currentRoom);
  const [admission, setAdmission] = useState(() => savedSeat(currentRoom()));
  const [view, setView] = useState<GameView | null>(null);
  const [players, setPlayers] = useState<number | undefined>();
  const [config, setConfig] = useState<GameConfig | null>(null);
  const [configAttempt, setConfigAttempt] = useState(0);
  const [roomInput, setRoomInput] = useState(currentRoom);
  const [busy, setBusy] = useState(false);
  const [online, setOnline] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [events, setEvents] = useState<PlayerEvent[]>([]);
  const [settlement, setSettlement] = useState<HandSettled | null>(null);
  const [pending, setPending] = useState(false);
  const [now, setNow] = useState(Date.now);
  const socket = useRef<WebSocket | null>(null);
  const sentAt = useRef<number | null>(null);
  const admissionRequest = useRef<{ key: string; id: string } | null>(null);

  useEffect(() => {
    let stopped = false;
    void api<GameConfig>("/api/config").then((settings) => {
      if (stopped) return;
      setConfig(settings);
      setPlayers(settings.default_player_count);
      setError("");
    }).catch((problem: Error) => { if (!stopped) setError("配置加载失败：" + problem.message); });
    return () => { stopped = true; };
  }, [configAttempt]);

  useEffect(() => {
    if (!admission) return;
    const seat = admission;
    let stopped = false;
    let terminal = false;
    let retry: number | undefined;
    let current: WebSocket | null = null;

    function applySnapshot(snapshot: GameView) {
      setView(snapshot);
      setNow(Date.now());
      if (sentAt.current === null || snapshot.state_version > sentAt.current || finished(snapshot)) {
        sentAt.current = null;
        setPending(false);
      }
    }

    async function connect() {
      try {
        const snapshot = await api<GameView>(gamePath(seat.game_id), seat.seat_token);
        if (stopped) return;
        sentAt.current = null;
        applySnapshot(snapshot);
        if (finished(snapshot)) { terminal = true; return; }
      } catch (problem) {
        if (!stopped) {
          setError((problem as Error).message);
          retry = window.setTimeout(connect, 2000);
        }
        return;
      }

      const url = new URL("/ws/games/" + encodeURIComponent(seat.game_id), location.href);
      url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
      const connection = new WebSocket(url);
      current = connection;
      socket.current = connection;
      connection.onopen = () => connection.send(JSON.stringify({ type: "authenticate", seat_token: seat.seat_token }));
      connection.onmessage = ({ data }) => {
        if (stopped) return;
        const message = JSON.parse(data) as ServerMessage;
        if (message.type === "snapshot") {
          applySnapshot(message.view);
          terminal = finished(message.view);
          setOnline(true);
          setError("");
        } else if (message.type === "events") {
          const visible = message.events.filter((event) => ["action_taken", "refund", "hand_voided"].includes(event.type));
          if (visible.length) {
            const newestHand = visible[visible.length - 1].hand_id;
            const newestFirst = visible.reverse();
            setEvents((previous) => [...newestFirst, ...previous].filter((event) => event.hand_id >= newestHand - 2));
          }
          for (const event of message.events) if (event.type === "hand_settled") setSettlement(event);
        } else if (message.type === "error") {
          if (message.code === "game_archived") terminal = true;
          sentAt.current = null;
          setPending(false);
          setError(message.message);
        }
      };
      connection.onclose = () => {
        if (stopped) return;
        setOnline(false);
        if (!terminal) retry = window.setTimeout(connect, 1000);
      };
    }
    void connect();
    return () => {
      stopped = true;
      window.clearTimeout(retry);
      current?.close();
      socket.current = null;
      sentAt.current = null;
    };
  }, [admission]);

  const deadline = view?.deadline_unix_ms;
  useEffect(() => {
    if (!deadline) return;
    const timer = window.setInterval(() => setNow(Date.now()), 200);
    return () => window.clearInterval(timer);
  }, [deadline]);

  function enter(id: string) {
    history.replaceState(null, "", id ? "?game=" + encodeURIComponent(id) : location.pathname);
    setRoom(id);
  }

  async function admit(mode: "create" | "join", event: FormEvent) {
    event.preventDefault();
    if (mode === "create" && !config) return;
    const id = roomInput.trim();
    if (mode === "join" && !/^[0-9a-f]{32}$/i.test(id)) {
      setError("请输入 32 位牌桌编号。");
      return;
    }
    const existing = mode === "join" ? savedSeat(id) : null;
    if (existing) {
      enter(id);
      setAdmission(existing);
      setError("");
      return;
    }
    const key = mode === "create" ? "create/" + players : "join/" + id;
    if (admissionRequest.current?.key !== key) admissionRequest.current = { key, id: requestId() };
    setBusy(true);
    setError("");
    try {
      const seat = mode === "create"
        ? await api<Admission>("/api/games", undefined, { request_id: admissionRequest.current.id, player_count: players })
        : await api<Admission>(gamePath(id) + "/join", undefined, { request_id: admissionRequest.current.id });
      sessionStorage.setItem(storageKey(seat.game_id), JSON.stringify(seat));
      admissionRequest.current = null;
      enter(seat.game_id);
      setAdmission(seat);
    } catch (problem) { setError((problem as Error).message); }
    finally { setBusy(false); }
  }

  async function start(restart = false) {
    if (!admission || !view) return;
    const operation = restart ? "restart" : "start";
    const key = operation + "/" + admission.game_id + "/" + view.state_version;
    if (admissionRequest.current?.key !== key) admissionRequest.current = { key, id: requestId() };
    setBusy(true);
    setError("");
    try {
      const request_id = admissionRequest.current.id;
      const body = restart ? { request_id, state_version: view.state_version } : { request_id };
      await api(gamePath(admission.game_id) + "/" + operation, admission.seat_token, body);
      admissionRequest.current = null;
    } catch (problem) { setError((problem as Error).message); }
    finally { setBusy(false); }
  }

  function leave() {
    setAdmission(null);
    setView(null);
    setEvents([]);
    setSettlement(null);
    setRoomInput("");
    setOnline(false);
    setPending(false);
    setError("");
    setNotice("");
    enter("");
  }

  function act(action: Action) {
    if (!view?.game || !online || sentAt.current !== null || socket.current?.readyState !== WebSocket.OPEN) return;
    sentAt.current = view.state_version;
    setPending(true);
    setError("");
    socket.current.send(JSON.stringify({
      type: "action", action, request_id: requestId(), state_version: view.state_version,
      hand_id: view.game.hand_id, attempt_id: view.game.attempt_id, street: view.game.street,
    }));
  }

  const game = view?.game;
  const remaining = deadline ? Math.max(0, Math.ceil((deadline - now) / 1000)) : 0;
  const yourTurn = view?.status === "active" && game?.actor === view.seat_id;
  const ownSeat = game?.seats.find((seat) => seat.seat === view?.seat_id);
  const currentSettlement = game?.settlement;
  const latestSettlement = currentSettlement ?? settlement;
  const handNote = latestSettlement?.results.find((result) => result.seat === view?.seat_id);
  const wins = latestSettlement && view ? [...new Set(latestSettlement.pots.flatMap((pot) => pot.payouts.map((payout) => payout.seat)))]
    .map((seat) => seatLabel(view, seat)).join("、") : "";

  return <main className="shell">
    <header className="masthead">
      <div className="brand"><span aria-hidden="true">♠</span><h1>Texas Hold’em</h1></div>
      {admission ? <button className="text-button" onClick={leave} disabled={busy}>返回大厅</button> : <span className="blinds">{config ? `盲注 ${chips(config.small_blind)} / ${chips(config.big_blind)}` : "正在读取配置…"}</span>}
    </header>
    {error && <div className="alert" role="alert">{error}{!config && <button onClick={() => setConfigAttempt((attempt) => attempt + 1)}>重试</button>}</div>}
    {!admission ? <section className="landing">
      <div className="landing-art" aria-hidden="true"><div className="felt-ring" /><Card code="As" /><Card code="Kh" /></div>
      <div className="landing-menu">
        <h2>入座开打</h2>
        <p>单人可开局，空位由机器人补齐。</p>
        <form onSubmit={(event) => void admit("create", event)}>
          <label htmlFor="players">牌桌人数</label>
          <div className="form-row">
            <select id="players" value={players ?? ""} onChange={(event) => setPlayers(Number(event.target.value))} disabled={busy || !config}>
              {Array.from({ length: config ? config.max_player_count - config.min_player_count + 1 : 0 }, (_, i) => i + config!.min_player_count).map((count) => <option value={count} key={count}>{count} 人</option>)}
            </select>
            <button className="primary" disabled={busy || !config}>创建牌桌</button>
          </div>
        </form>
        <form className="join" onSubmit={(event) => void admit("join", event)}>
          <label htmlFor="room">牌桌编号</label>
          <div className="form-row">
            <input id="room" spellCheck={false} autoComplete="off" value={roomInput} onChange={(event) => setRoomInput(event.target.value)} required disabled={busy} />
            <button disabled={busy}>加入</button>
          </div>
        </form>
      </div>
    </section> : !view ? <p role="status">正在连接牌桌…</p>
      : view.status === "lobby" ? <section className="lobby">
        <h2>等待开赛</h2>
        <p>{view.players.length} / {view.player_count} 人已入座</p>
        <label htmlFor="invite">牌桌编号</label>
        <div className="form-row">
          <input id="invite" value={room} readOnly onFocus={(event) => event.target.select()} />
          <button onClick={async () => {
            try { await navigator.clipboard.writeText(room); setNotice("已复制牌桌编号"); }
            catch { setNotice("请选中上方的牌桌编号并复制"); }
          }}>复制</button>
        </div>
        {notice && <p role="status">{notice}</p>}
        {view.players.find((player) => player.seat_id === view.seat_id)?.is_host
          ? <button className="primary" disabled={busy || !online} onClick={() => void start()}>开始游戏</button>
          : <p>等待房主点击开始游戏。</p>}
      </section> : game ? <>
        <div className="game-layout">
          <div className="table-meta">
            <div><span>第 {game.hand_id} 手</span><span>{streets[game.street]}</span></div>
            <span className={yourTurn ? "your-turn" : ""} role="status">
              {view.status === "finished" ? "冠军 · " + seatLabel(view, game.champion!)
                : view.status === "interrupted" ? "对局已中断"
                : view.status === "paused" ? "牌桌暂停"
                : !online ? "正在重连…"
                : view.status === "between_hands" ? "本手已结算"
                : game.actor === null ? "等待结算"
                : yourTurn ? "轮到你 · " + remaining + " 秒" : seatLabel(view, game.actor) + " 思考中"}
            </span>
          </div>
          <div className="table-column">
            <section className="table" aria-label="牌桌">
              <div className="opponents">{game.seats.filter((seat) => seat.seat !== view.seat_id).map((seat) => <SeatPanel key={seat.seat} seat={seat} view={view} />)}</div>
              <div className="board">
                <div className="board-cards" aria-label="公共牌">
                  {Array.from({ length: 5 }, (_, index) => game.board[index] ? <Card key={index} code={game.board[index]} /> : <span className="card empty" key={index} aria-hidden="true" />)}
                </div>
                <div className="pot"><span>底池</span><strong>{chips(game.pot)}</strong></div>
              </div>
              {ownSeat && <SeatPanel seat={ownSeat} view={view} />}
            </section>
            <div className="action-dock">
              {game.legal_actions.length > 0 && view.status === "active"
                ? config && <ActionBar chipUnit={config.chip_unit} key={view.state_version} specs={game.legal_actions} locked={!online || pending || remaining === 0} onAction={act} />
                : view.status === "between_hands" ? <div className="next-hand">
                  {view.players.find((player) => player.seat_id === view.seat_id)?.is_host
                    ? <button className="primary" disabled={busy || !online} onClick={() => void start(true)}>再来一局</button>
                    : <p>等待房主点击“再来一局”。</p>}
                </div>
                  : <p>{view.status === "finished" ? "本场比赛已结束。" : view.status === "interrupted" ? "可返回大厅创建新对局。" : "请等待下一次行动。"}</p>}
            </div>
          </div>
          <aside className="hand-log">
            <h2>牌局记录</h2>
            {handNote && <div className="settlement">
              <small>第 {currentSettlement ? game.hand_id : settlement?.hand_id} 手结算</small>
              <strong>{wins || "底池已结算"}</strong>
              <span>你的净变化 {signedChips(handNote.net_change)}</span>
            </div>}
            {events.length ? <ul>{events.map((event, index) => <li key={index}
              className={index > 0 && events[index - 1].hand_id !== event.hand_id ? "hand-divider" : undefined}><small>第 {event.hand_id} 手</small>
              {event.type === "action_taken" ? seatLabel(view, event.seat) + " · " + labels[event.action.type]
                + ("amount" in event.action ? " " + chips(event.action.amount) : "") + (event.timed_out ? "（超时）" : "")
                : event.type === "refund" ? seatLabel(view, event.seat) + " · 退回 " + chips(event.amount) : "本手作废，重新发牌"}
            </li>)}</ul> : <p>玩家行动会显示在这里。</p>}
          </aside>
        </div>
        <div className="result-panels">
          <section className="chip-ledger" aria-labelledby="chip-ledger-title">
            <h2 id="chip-ledger-title">筹码记录</h2>
            <div className="ledger-scroll">
              <table>
                <thead><tr><th scope="col">玩家</th><th scope="col">可用筹码</th><th scope="col">累计补发</th><th scope="col">总筹码</th><th scope="col">本局输赢</th></tr></thead>
                <tbody>{game.seats.map((seat) => {
                  // Archived v1.0 tables predate rebuys; their starting table total was fixed.
                  const total = seat.total_chips ?? seat.stack + (view.status === "finished" ? 0 : seat.hand_paid)
                    - game.seats.reduce((sum, player) => sum + player.start_stack, 0) / game.seats.length;
                  const net = currentSettlement?.results.find((result) => result.seat === seat.seat)?.net_change ?? 0;
                  return <tr key={seat.seat} className={seat.seat === view.seat_id ? "ledger-self" : ""}>
                    <th scope="row">{seatLabel(view, seat.seat)}{view.players.find((player) => player.seat_id === seat.seat)?.is_host && <small>房主</small>}</th>
                    <td>{chips(seat.stack)}</td>
                    <td>{chips(seat.rebuy_total ?? 0)}</td>
                    <td className={balanceColor(total)}>{chips(total)}</td>
                    <td className={balanceColor(net)}>{signedChips(net)}</td>
                  </tr>;
                })}</tbody>
              </table>
            </div>
          </section>
          {currentSettlement && <ShowdownPanel result={currentSettlement} view={view} winners={wins} />}
        </div>
      </> : <p role="status">牌桌已中断，可返回大厅创建新对局。</p>}
  </main>;
}
