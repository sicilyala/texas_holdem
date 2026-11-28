# Basic bot strategy

The server uses `poker_agent::choose` with the acting player's `PlayerView` and the
room's `GameConfig`. It does not receive the game, real deck, burn cards, RNG, or
other players' unexposed hole cards. The rule engine remains the source of legal
actions. The UI and start commands are unchanged.

## Preflop ranges and position

Cards are assigned to the first matching tier. Suited means both cards have the
same suit. BB means the configured big blind.

| Tier | Hands | Use |
| --- | --- | --- |
| 4 | QQ, KK, AA | Premium, eligible for conditional shove |
| 3 | TT, JJ, AK | Value re-raise and high-commitment call candidates |
| 2 | 77–99, AJ, AQ, suited KJ/KQ | Continue against a raise |
| 1 | Other pairs, other suited aces, QT/QJ/KT/KJ/KQ; late position also A8–AT and suited connectors or one-gappers with low card at least 5 | Unraised pot candidates |
| 0 | Remaining hands | Check for free, otherwise fold |

Early and blind positions use the base range. Late position adds the tier-1
hands above. Late means button or cutoff among the non-blind positions in a
multiway hand; with two players it means button/small blind. Starting positions
use seats present at the start of the hand and do not change after a fold.
Postflop, position means acting last among players who can still bet. All-in
players remain in Equity calculations but do not determine betting position.

An unopened pot permits tiers 1–4 to raise; facing a current bet above 1 BB,
only tiers 2–4 continue and tiers 3–4 can value re-raise. This uses current price,
not reconstructed 3-bet history. Call candidates must also pass the Equity and
price checks. A free Check is never rejected by the range filter.

## Equity and call decisions

Each evaluated decision uses 384 Monte Carlo samples. A fixed `StdRng` seed
makes the same observation reproducible within the locked dependency version.
Randomness estimates unknown cards; it does not select a random action or size.
All publicly known cards are removed from the sampling deck. Unknown opponent
hands use a uniform distribution, without replacement; board runouts use the
same sampled deck. The existing core evaluator compares the best five cards.
Ties receive fractional shares.

After adding the actual Call cost to the hero's contribution, contributions are
split into pot layers. Folded money remains in each pot. Layers above the hero's
contribution are excluded. A player who can still respond and cover a layer is
conservatively included as a competitor even if not yet caught up; no future
chips are added for them. This avoids assuming a pending responder will fold.
Expected return is the sum of each layer's amount times the hero's sampled share.

A Call requires expected return at least Call cost plus 6% of the contestable
pot. If the Call costs at least half the hero's remaining stack, the margin is
15%. High-commitment calls additionally require tier 3+ Preflop; Postflop they
require a private two-pair-or-better combination, or a strong draw whose Equity
exceeds the price by at least 20 percentage points. A draw can qualify against
an all-in opponent even without fold equity. Board-only pairs/trips/quads do not
qualify as private made strength. A free Check remains available.

These margins are conservative heuristics. Equity against uniform hands is not
calibrated to an opponent's betting range. Early-street estimates exclude future
betting costs, folds, and Equity realization; they are not complete game EV.

## Bets, raises, and all-in

| Action | Default |
| --- | --- |
| Preflop open | Raise to 3 BB plus 1 BB per other non-BB player currently limping |
| Preflop re-raise | Raise to 3 times the current highest street contribution |
| Postflop value bet | Half pot, or three-quarter pot with Equity at least 85% |
| Postflop raise | Current highest contribution plus half the pot after calling |
| Postflop value eligibility | Private made hand, Equity at least 62% without a Call cost or 78% when facing a bet |
| Semi-bluff | Half-pot bet or the standard Postflop raise formula |

The engine's `BetTo` and `RaiseTo` amounts are street totals. The policy clamps
targets to the legal interval and rechecks commitment. A normal value action may
spend at most half the remaining stack; a semi-bluff may spend at most a quarter.
If the minimum legal size exceeds the cap, the policy falls back to Call,
Check, or Fold. A clamped amount that spends the entire stack is rejected unless
the separate shove conditions pass.

A semi-bluff requires Flop or Turn, at most two non-folded opponents, last betting
position, at least one opponent who can still fold, and a strong draw. Strong
draws are four to a flush involving a private card, or at least eight straight
completion cards involving a private card; a gutshot alone does not qualify.
Equity must be at least 38%. Facing a bet additionally requires an acceptable
Call and a price no greater than 20% of the contestable pot. A semi-bluff alone
does not trigger a shove.

A proactive shove requires tier 4 Preflop or a private trips-or-better hand
Postflop, plus Equity of at least 72% Preflop or 85% Postflop. It also requires
an effective stack no more than 10 BB or one current pot. Effective stack is the
hero's remaining stack capped at the largest amount a non-folded opponent could
match on this street. With deeper effective stacks, only private quads or a
straight flush and Equity of at least 97% can shove. Short stacks alone never
trigger a shove. Calling off the stack uses the separate call conditions above.

## Verification

Strategy tests cover range and position changes, free Check, Preflop sizing and
Call prices, value sizing, strong and weak draws, position and opponent-count
restrictions on semi-bluffs, all-in gates, positive draw all-in calls, known
wins/losses/ties, folded money, Side pot eligibility, reproducibility, and full
seeded 2/5/8-player hosted hands with engine-accepted actions. Network tests also
cover bots finishing a hand and the host controlling the next deal.

The ignored `test_decision_timing` test measures the complete public `choose`
interface in release mode for 2/5/8 players and all four streets. On the local M4,
10 repetitions per case measured complete-decision means of 0.38–2.38 ms with
384 samples. These are local measurements, not a worst-case bound or a
concurrent-load benchmark. The bounded sampling stays inside the existing table
lock; no inference service or task scheduling layer was added.

The strategy is a basic heuristic opponent. It has no opponent learning, full
betting-history model, solver, training workflow, or guaranteed win rate.

## Crate interface and ownership

`crates/poker-agent` owns the implementation. Its only public decision function is
`choose(&PlayerView, &GameConfig) -> Option<Action>`. Inputs must be the acting
player's engine-generated observation and the same game's configuration. The
caller owns visibility filtering. Missing/out-of-range actor, missing actor hole
cards, or empty legal actions return `None`; other malformed observations are
unsupported. The function is synchronous and has no I/O or game-state mutations.

Server session code obtains the observation, calls the agent, and submits the
result to the core engine. Timing, rooms, broadcasting, and errors stay in Server.
The agent depends only on `poker-core` and `rand`. Python bindings are separate.

Public behavior tests live in `crates/poker-agent/tests/test_strategy.rs`; exact
Equity and pot-layer arithmetic tests remain private in `src/test_math.rs`.
The extraction fixture records 15 complete hosted hands (five seeds at each of
2/5/8 players) from the implementation before it moved. The regression test
compares every selected action against that fixture. Fixtures use the repository
configuration that was current at extraction; changing game settings can require
an intentional review of the fixture.

`Justfile` includes the agent in Rust checks and tests. The existing server
`--dev` watcher includes the agent source and manifest, so saving strategy code
triggers a rebuild. The strategy parameters and action behavior are unchanged by
this crate extraction.

Extraction verification on 2026-11-28 passed 62 Rust tests across Core, Agent,
Server, and network integration, plus the manually run release timing test.
All 68 actions in the 15-hand extraction fixture matched. Full decision timing
means were 0.39–2.46 ms after extraction versus 0.32–2.42 ms immediately before
it (10 repetitions per scenario); these short runs do not establish a precise
performance difference. The implementation function bodies and sampling order
were preserved. A real `--dev` run with a temporary database and ephemeral port
confirmed that an Agent source save rebuilt both crates and restarted Server.
