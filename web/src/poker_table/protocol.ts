type SimpleAction = "FOLD" | "CHECK" | "CALL" | "ALL_IN";
type AmountAction = "BET_TO" | "RAISE_TO";
export type Action = { type: SimpleAction } | { type: AmountAction; amount: number };
export type ActionSpec =
  | { type: "FOLD" | "CHECK" }
  | { type: "CALL" | "ALL_IN"; amount: number }
  | { type: AmountAction; min_to: number; max_to: number };
export type Street = "preflop" | "flop" | "turn" | "river" | "showdown";

export interface Admission {
  game_id: string;
  seat_id: number;
  seat_token: string;
}

export interface Seat {
  seat: number;
  stack: number;
  start_stack: number;
  hand_paid: number;
  rebuy_total?: number;
  total_chips?: number;
  street_paid: number;
  folded: boolean;
  all_in: boolean;
  rank: number | null;
  hole_cards: [string, string] | null;
}

export interface GameView {
  game_id: string;
  status: "lobby" | "active" | "between_hands" | "paused" | "finished" | "interrupted";
  player_count: number;
  seat_id: number;
  players: { seat_id: number; kind: "human" | "bot"; is_host: boolean }[];
  state_version: number;
  deadline_unix_ms: number | null;
  game: {
    hand_id: number;
    attempt_id: number;
    street: Street;
    actor: number | null;
    champion: number | null;
    button: number;
    small_blind: number;
    big_blind: number;
    pot: number;
    board: string[];
    seats: Seat[];
    legal_actions: ActionSpec[];
    settlement?: HandSettlement | null;
  } | null;
}

interface EventBase {
  hand_id: number;
  attempt_id: number;
}

export interface HandSettlement {
  pots: { amount: number; payouts: { seat: number; amount: number }[] }[];
  results: { seat: number; net_change: number }[];
  showdown: {
    seat: number;
    place: number;
    best_hand: { rank: { category: number; tiebreak: number[] }; cards: string[] };
  }[];
}

export type HandSettled = EventBase & HandSettlement & { type: "hand_settled" };

export type PlayerEvent = EventBase & (
  | { type: "action_taken"; seat: number; action: Action; timed_out: boolean }
  | { type: "refund"; seat: number; amount: number }
  | { type: "hand_voided" }
  | { type: "hand_started" | "hole_cards" | "board_dealt" | "cards_revealed" }
  | HandSettled
);

export type ServerMessage =
  | { type: "snapshot"; view: GameView }
  | { type: "events"; events: PlayerEvent[]; state_version: number }
  | { type: "ack"; request_id: string; state_version: number }
  | { type: "error"; code: string; message: string; request_id?: string };

export function requestId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export const gamePath = (id: string) => "/api/games/" + encodeURIComponent(id);

export async function api<T>(path: string, token?: string, body?: object): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method: body ? "POST" : "GET",
      headers: {
        ...(token ? { Authorization: "Bearer " + token } : {}),
        ...(body ? { "Content-Type": "application/json" } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new Error("无法连接游戏服务。请确认 Rust 服务和网页都在运行。");
  }
  const data = await response.json().catch(() => null);
  if (!response.ok || data === null) {
    throw new Error(data?.message ?? "游戏服务暂时无法响应。请检查后端终端。");
  }
  return data as T;
}

export interface GameConfig {
  ruleset_id: string;
  min_player_count: number;
  max_player_count: number;
  default_player_count: number;
  chip_unit: number;
  small_blind: number;
  big_blind: number;
  initial_stack: number;
  action_timeout_seconds: number;
}
