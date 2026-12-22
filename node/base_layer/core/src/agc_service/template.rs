// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c: **the rational block template** (H-7, JR-4, D-34 condition ii). A node's default template adds a payment only
// if the coinbase does not fall: `PaymentMempool::select_for_block(cap, m, reserved)` walks the pool highest fee-per-byte
// first, stops at the byte cap, and **skips any payment whose fee does not cover the width penalty it would newly cause** at
// the effective median `m` (threshold 1.0, Monero's: `tx_pool.cpp:1626`). Below `m` the marginal penalty is zero, so under
// ordinary load the template is just "highest fee per byte first".
//
// ⛔ **Changing this rule is consensus-adjacent** (JR-4): P2Pool (D-28) does not choose transactions for an aux chain, so every
// AGC block's contents come from the finder's own node, and the default reaches every pool member. If the default filled
// blocks to `2M`, the median would widen with no attacker at all.
//
// The selection is then judged the way an apply would judge it (`AgcChainState::preview_block`: the byte cap, the in-block
// duplicate scans, every payment through the payment check), which also derives the `note_root`, the `body_root` and the
// coinbase amount `reward + fees - P` from the miner's configured `(pk, tag_field)` and nothing else it chose. The bound `P <=
// C1 * (W - M)` (D-34) is stated once, in the consensus manager's coinbase call site that `preview_block` reaches (NFR4); this
// file does not restate it.
//
// ⛔ **One payment must not stop every block** (D-82 §5; JR-4, I-10, D-26). If `preview_block` refuses the selection and blames
// one payment (`AgcChainState::blamed_payment`: a payment check that fails, or an output commitment repeated inside the
// block), that payment is DROPPED from the selection and the template retried, at most `MAX_TEMPLATE_DROPS` times. Admission
// refuses the payments that can never be mined (`MempoolRejectReason::SelfDuplicateOutput`); this drop is what clears one
// that is already in the pool, or one that went stale since. ⭐ At the bound the template DEGRADES to coinbase-only with a `warn`
// and `AgcTemplate::degraded_after` set (D-85 §7): it does not fail closed on a liveness path, and errs only if not even a
// coinbase-only block can be built.
//
// **Story 2.20: the template carries Mechanism 3's items too.** The lane (`item_lane.rs`) hands over its items in arrival order
// within `m3_block_budget` of the effective median (the block's own limit, D-130), and they are judged WITH the payments by
// `AgcChainState::preview_body`, whose item pass runs before any payment proof is paid for. A refusal that names an item
// (`AgcStateError::Item { kind, index }`, `kind` = `award`, `stage action` or `cancellation`) drops THAT item and retries, at most
// `MAX_TEMPLATE_ITEM_DROPS` times (a retry costs no proof verification). At the bound the items are CUT to the prefix the refused
// pass had already accepted (the item pass judges awards, then stage actions, then cancellations, in order), once: a pending set
// that is valid item by item but not together (every item passes the lane's check alone, so the lane keeps them) must still let
// some of them be mined, or the same refusal comes back every block. A refusal about the items as a whole (`items`, `credit`,
// `fees`), or a refused cut, drops every item and keeps the payments, with a `warn`. The payment drop bound and the coinbase-only fallback are
// unchanged.
//
// **Story 23.7 (D-849 item 4): while payments wait, at most one city item is chosen before them.** The order is then: any reserved re-key run,
// one city item, the payments, further city items if there is room and their fee covers the width penalty they add, the Foundation's payments,
// the term items. A TEMPLATE rule, not a validity rule: the block's item budget, its counts and its list order are unchanged.
use super::{
    item_lane::{ItemLane, ItemSelection},
    mempool::AgcMempool,
};
use crate::{
    blocks::agc_block::{AgcBlock, AgcBlockBody, AgcBlockError, CoinbaseOutput, EMPTY_LISTS_WIRE_BYTES, TWO_INPUT_COUNT_BYTES},
    chain_storage::{
        agc_state::{AgcChainState, AgcStateError, BlockPreview, PaymentCheck},
        chain_model_driver::DrivenTemplate,
        foundation::{term::TermItem, FoundationPayment, FoundationStoreError},
    },
    validation::payment::{AnyPayment, PaymentTransaction, TwoInputPayment, TAG_FIELD_LEN},
};
use tari_transaction_components::consensus::consensus_constants::MAX_MONERO_COINBASE_PREFIX_SIZE;

/// Story 17.17 (DR-15): the bytes the template reserves for the header ABOVE the length the miner declares. Since Story 17.18 the header is
/// outside the fee weight, so the reserve is held against the ABSOLUTE CEILING alone (see [`template_fee_weight_cap`]). **A node-local template
/// policy, never a `mechanisms.md` section 2 constant and never a validity rule** (no other node can observe it).
///
/// Justified from the measurement in `testnet/results/story-17-17/README.md`: over the newest 1,000 P2Pool-found Monero blocks
/// (19.5 days) a coinbase prefix grows 39 B per output, p50 is 43 outputs (about 1,772 B) and the maximum seen 57 (about 2,318 B), so the
/// distance from the median to the maximum seen is about 550 B (p99: about 390 B). 1,024 B (26 outputs) is about twice the largest
/// growth seen. It is NOT a bound on what an attacker on P2Pool's side chain could make a coinbase carry (DR-3).
pub const TEMPLATE_HEADER_MARGIN_BYTES: usize = 1_024;

/// The longest header declaration the template accepts: Monero's coinbase prefix bound plus the margin.
pub const MAX_DECLARED_HEADER_BYTES: usize = MAX_MONERO_COINBASE_PREFIX_SIZE + TEMPLATE_HEADER_MARGIN_BYTES;

/// Story 17.17 (H3, H4): a declared or real header length the template will not build for. Judged BEFORE anything is built.
pub fn check_header_lengths(declared: usize, real: Option<usize>) -> Result<(), TemplateError> {
    if declared == 0 || declared > MAX_DECLARED_HEADER_BYTES {
        return Err(TemplateError::HeaderDeclarationRefused { declared, max: MAX_DECLARED_HEADER_BYTES });
    }
    if let Some(real) = real {
        if real > declared.saturating_add(TEMPLATE_HEADER_MARGIN_BYTES) {
            return Err(TemplateError::HeaderLongerThanDeclared { declared, real, margin: TEMPLATE_HEADER_MARGIN_BYTES });
        }
    }
    Ok(())
}

/// **The most fee weight a template may fill** (Story 17.18): `max_block_bytes(M)` as it is, since neither the declared header nor the
/// margin is in the fee weight, and never so much that the whole block would pass the absolute ceiling under the declared header plus
/// [`TEMPLATE_HEADER_MARGIN_BYTES`]. Below the ceiling the second bound is idle.
fn template_fee_weight_cap(max_fee_weight: u128, declared_header: usize) -> u128 {
    max_fee_weight.min(
        phase1_math::BLOCK_CEILING_BYTES
            .saturating_sub(declared_header as u128)
            .saturating_sub(TEMPLATE_HEADER_MARGIN_BYTES as u128),
    )
}

/// Why no template was built.
#[derive(Debug, thiserror::Error)]
pub enum TemplateError {
    #[error("state: {0}")]
    State(#[from] AgcStateError),
    /// Story 2.6g: the coinbase bytes a miner sent are not `pk (32 B, canonical) ‖ tag_field (32 B)`, or the block built from the
    /// template cannot be encoded.
    #[error("block: {0}")]
    Block(#[from] AgcBlockError),
    /// Story 2.6g: the host has no mempool to build from (its payment validator could not be built at start). A server-side
    /// fault, never the requester's.
    #[error("the host has no mempool: {0}")]
    MempoolUnavailable(String),
    /// `MAX_TEMPLATE_DROPS` payments were dropped, the next selection was still refused, AND the coinbase-only fallback was
    /// refused too (D-85 F2: the template degrades before it errs, so this is reached only when not even an empty block can be
    /// built). `last` is the fallback's refusal, the reason no template exists; the selection's own refusal is in the `warn`.
    #[error("{dropped} payments were dropped from the template and the coinbase-only fallback was refused too: {last}")]
    TooManyDrops { dropped: usize, last: Box<AgcStateError> },
    /// Story 17.17 (DR-15, H3): the real header is longer than the declared one by more than the margin, so a template filled to the
    /// absolute ceiling would be over it once the header is mined in. Refused before anything is built.
    #[error("the real header ({real} B) is longer than the declared {declared} B plus the {margin} B margin")]
    HeaderLongerThanDeclared { declared: usize, real: usize, margin: usize },
    /// Story 17.17 (H4): a declared header length of zero or above the largest header plus the margin is not trusted.
    #[error("the declared header length {declared} B is zero or above the largest {max} B")]
    HeaderDeclarationRefused { declared: usize, max: usize },
}

/// A block template: the payments chosen, and what the node derived for them.
#[derive(Debug)]
pub struct AgcTemplate {
    /// The payments in block order, highest fee per byte first.
    pub payments: Vec<PaymentTransaction>,
    /// Story 14.8a: the two-input payments (the sixth list), in block order, highest fee per byte first. Both lists come from ONE fee-per-byte walk
    /// of the pool; each payment is placed in its own shape's list.
    pub two_input_payments: Vec<TwoInputPayment>,
    /// The roots a header over this body must carry and the coinbase the node derived.
    pub preview: BlockPreview,
    /// Story 2.20: the Mechanism 3 items in block order (awards, stage actions, cancellations).
    pub items: ItemSelection,
    /// The coinbase output the template carries (the miner's configured `(pk, tag_field)`).
    pub coinbase: CoinbaseOutput,
    /// `Some(dropped)` when the template DEGRADED to coinbase-only at the drop bound (D-85 §7): the signal, beside the `warn`,
    /// that the pool holds payments that cannot be mined. `None` for an ordinary template.
    pub degraded_after: Option<usize>,
}

/// The most payments one template build will drop and retry over (D-82 §5). Each retry judges the selection again, a proof
/// verification per payment, so the bound is what keeps a pool of unminable payments from being unbounded work (I-10).
pub const MAX_TEMPLATE_DROPS: usize = 16;

/// Story 2.20: the most items one template build will drop and retry over. An item retry is the item pass alone (no payment proof is
/// verified: `plan_block` judges items first), so the bound is higher than the payments'.
pub const MAX_TEMPLATE_ITEM_DROPS: usize = 64;

/// Which item of the body a refusal blames: the list and the index in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlamedItem {
    Award(usize),
    Stage(usize),
    Cancel(usize),
}

/// **Which item a refusal names** (`AgcStateError::Item { kind, index }`), if the index is inside its list.
fn blamed_item(error: &AgcStateError, body: &AgcBlockBody) -> Option<BlamedItem> {
    match error {
        AgcStateError::Item { kind: "award", index, .. } if *index < body.awards.len() => Some(BlamedItem::Award(*index)),
        AgcStateError::Item { kind: "stage action", index, .. } if *index < body.stage_actions.len() => {
            Some(BlamedItem::Stage(*index))
        },
        AgcStateError::Item { kind: "cancellation", index, .. } if *index < body.cancels.len() => {
            Some(BlamedItem::Cancel(*index))
        },
        _ => None,
    }
}

fn clear_items(body: &mut AgcBlockBody) {
    body.awards.clear();
    body.stage_actions.clear();
    body.cancels.clear();
}

/// Whether the body carries a Mechanism 3 item. ⚠️ It INTENTIONALLY excludes the Foundation's list (Story 8.7d): that list is dropped
/// on its own, first and separately, so a Foundation refusal never costs the block its items.
fn carries_items(body: &AgcBlockBody) -> bool {
    !(body.awards.is_empty() && body.stage_actions.is_empty() && body.cancels.is_empty())
}

/// **The Foundation's payments for a template, chosen LAST** (Story 8.7d, D-206): the first `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` of the
/// lane's contiguous run, in `seq` order, each only if it still fits what the ordinary payments left: under the block cap, inside what
/// is left of Mechanism 3's byte share (`m3_left`: the Foundation's bytes share the 5 %), and with a fee that covers the marginal width
/// penalty it newly causes (the rational template's rule, H-7), and not yet expired at `height`, the block's (Story 17.19). The first that does not fit ends the run (a later `seq` cannot go
/// before it). `used` is everything the template already carries.
fn select_foundation_last(
    lane: &ItemLane,
    height: u64,
    used: u128,
    cap: u128,
    m: u128,
    m3_left: u128,
) -> Vec<FoundationPayment> {
    let (mut used, mut m3_used) = (used, 0u128);
    let mut out = Vec::new();
    for p in lane.select_foundation(phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK) {
        // Story 17.19 (DW-566): a payment at or past its `expiry_height` at the block's height would be refused (`Expired`), so it is never offered. The
        // existing contiguity rule ends the run there: a later `seq` cannot go before it.
        // The window's other end too: the apply would refuse it (`ExpiryTooFar`), e.g. an entry a reorg to a lower height left in the lane.
        if height >= p.expiry_height || p.expiry_height > height.saturating_add(phase1_math::FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS) {
            break;
        }
        let size = p.wire_size() as u128;
        let new_used = used.saturating_add(size);
        let marginal = phase1_math::width_penalty(new_used, m).saturating_sub(phase1_math::width_penalty(used, m));
        if new_used > cap || m3_used.saturating_add(size) > m3_left || u128::from(p.fee) < marginal {
            break;
        }
        used = new_used;
        m3_used += size;
        out.push(p);
    }
    out
}

/// **The Foundation's term decision items for a template, chosen LAST of all** (Story 10.2, D-215), except while a city re-key batch waits, when they
/// are chosen FIRST (Story 17.16, see [`build_template_bounded`]): the longest prefix of the lane's run one block
/// may carry (`ItemLane::select_term`: one seal, first, then `TERM_CHUNKS_PER_BLOCK` chunks), each only if it still fits what the ordinary
/// payments, the Mechanism 3 items and the Foundation's payments left (when chosen first: what the coinbase and the list counts left, with
/// the whole share): under the block cap, inside what is left of the 5 % share (`m3_left`), and
/// with a fee (the derived `FEE_PRICE_PER_BYTE x size`, paid by the Foundation's balance to the miner) that covers the marginal width penalty it newly
/// causes. The first that does not fit ends the run (a later item may depend on it).
fn select_term_last(lane: &ItemLane, used: u128, cap: u128, m: u128, m3_left: u128) -> Vec<TermItem> {
    let mut used = used;
    let mut out = Vec::new();
    for item in lane.select_term(usize::try_from(m3_left).unwrap_or(usize::MAX)) {
        let size = item.wire_len() as u128;
        let new_used = used.saturating_add(size);
        let marginal = phase1_math::width_penalty(new_used, m).saturating_sub(phase1_math::width_penalty(used, m));
        let fee = phase1_math::FEE_PRICE_PER_BYTE.saturating_mul(size);
        if new_used > cap || fee < marginal {
            break;
        }
        used = new_used;
        out.push(item);
    }
    out
}

/// Story 17.17 (DR-15): [`build_template`] for a caller that KNOWS the real header length (the template normally runs before the proof of
/// work exists, so the live path declares only). Refuses before building when `real` exceeds `declared` plus the margin.
pub fn build_template_checked<V: PaymentCheck, W: PaymentCheck>(
    mempool: &AgcMempool<V>,
    state: &mut AgcChainState<W>,
    coinbase: &CoinbaseOutput,
    declared: usize,
    real: usize,
) -> Result<AgcTemplate, TemplateError> {
    check_header_lengths(declared, Some(real))?;
    build_template(mempool, state, coinbase, declared)
}

/// Builds the template for the next block on `state`'s tip from the pool, for a miner whose header will serialize to
/// `header_bytes`. Story 17.18: the header is not in the fee weight, so neither the selection's width penalty nor the coinbase amount
/// depends on it; it counts only against the absolute ceiling on the whole block.
///
/// A selection `preview_block` refuses because of one payment loses that payment and is judged again (see the file comment);
/// a refusal that blames no payment is returned as it is.
pub fn build_template<V: PaymentCheck, W: PaymentCheck>(
    mempool: &AgcMempool<V>,
    state: &mut AgcChainState<W>,
    coinbase: &CoinbaseOutput,
    header_bytes: usize,
) -> Result<AgcTemplate, TemplateError> {
    build_template_bounded(mempool, state, coinbase, header_bytes, MAX_TEMPLATE_ITEM_DROPS)
}

/// [`build_template`] with the item-drop bound given (so a test can reach it without 65 blamed items).
pub(crate) fn build_template_bounded<V: PaymentCheck, W: PaymentCheck>(
    mempool: &AgcMempool<V>,
    state: &mut AgcChainState<W>,
    coinbase: &CoinbaseOutput,
    header_bytes: usize,
    max_item_drops: usize,
) -> Result<AgcTemplate, TemplateError> {
    build_template_reserving(mempool, state, coinbase, header_bytes, max_item_drops, true)
}

/// [`build_template_bounded`] with the re-key reserve (Story 17.16) allowed or not: it is off for the one rebuild after the state refuses the reserved
/// term items, so that their space goes back to everything else.
fn build_template_reserving<V: PaymentCheck, W: PaymentCheck>(
    mempool: &AgcMempool<V>,
    state: &mut AgcChainState<W>,
    coinbase: &CoinbaseOutput,
    header_bytes: usize,
    max_item_drops: usize,
    may_reserve: bool,
) -> Result<AgcTemplate, TemplateError> {
    check_header_lengths(header_bytes, None)?;
    // Story 17.18: every figure below (the cap, what is used, the penalty the rational rule weighs) is a FEE WEIGHT, the body's bytes. The
    // declared header and the Story 17.17 margin are held only against the absolute ceiling.
    let cap = template_fee_weight_cap(state.widths()?.max_block_bytes().map_err(AgcStateError::from)?, header_bytes);
    let m = state.widths()?.effective_median().map_err(AgcStateError::from)?;
    // Story 17.21: the list counts of the NEXT block's version (see below).
    let counts_bytes = state.next_block_counts_wire_bytes()?;
    debug_assert!(counts_bytes >= EMPTY_LISTS_WIRE_BYTES + TWO_INPUT_COUNT_BYTES, "a version's set carries at least version 0's six counts");
    // The body's fixed bytes: the coinbase, the payment count and the list counts (no header: Story 17.18).
    let fixed = (32 + TAG_FIELD_LEN as u128) + 4 + counts_bytes as u128;
    let budget = phase1_math::m3_block_budget(m);
    // ⭐ Story 17.16 (D-829 A3, DW-1043): **the re-key reserve.** While a city re-key batch waits in the lane, the term and re-key items are chosen
    // FIRST, from the whole Mechanism 3 budget, so awards and stage items (which a holder of stolen city keys can fill blocks with) cannot crowd the
    // answer to the theft out. It is `select_term`'s own run (seal, chunks, batches), so a batch behind a term upload waits only for that upload,
    // which only the Foundation signs. ⛔ **A TEMPLATE rule, not a validity rule** (`mechanisms.md` section 5 item 11): the body order, the budget,
    // `REKEY_ITEMS_PER_BLOCK` and every consensus check are unchanged. With no batch queued the order is Story 10.2's: term items LAST of all.
    let rekey_waits = may_reserve && mempool.lane().holds_rekey();
    let reserved_term = if rekey_waits {
        select_term_last(mempool.lane(), fixed, cap, m, budget)
    } else {
        Vec::new()
    };
    let reserved_term_bytes: u128 = reserved_term.iter().map(|t| t.wire_len() as u128).sum();
    // Story 2.20: Mechanism 3's items next, within what is left of the block's own budget for them (D-130), in arrival order.
    // ⭐ Story 23.7 (D-849 item 4, DW-1653): **while payments wait, at most ONE city item goes in before them.** The budget's floor is above the
    // median floor since D-846, so city items chosen first could take more than half of a quiet block. Further city items follow the payments
    // (below), if there is room and their fee covers the width penalty they add. With no payment waiting the items are chosen as before.
    let items_budget = usize::try_from(budget.saturating_sub(reserved_term_bytes)).unwrap_or(usize::MAX);
    let payments_wait = !mempool.pool().is_empty();
    let mut items = mempool.lane().select_for_block_where(items_budget, |taken, _| !payments_wait || taken == 0);
    // What the body carries before its payments counts against the cap and toward the width the penalty is charged on: the
    // coinbase output (pk + tag field), the 4-byte payment count, and the items with their counts. Not the header (Story 17.18).
    // The four list counts are on the wire even when every list is empty, so they are always reserved.
    // ⭐ Story 8.7d (D-206): the Foundation's payments are NOT in this reserve. The ordinary payments are chosen FIRST, as if there were
    // no Foundation payment, and the Foundation's go in LAST, into what is left: a Foundation payment never delays or evicts an
    // ordinary one.
    // Story 14.8a: and the sixth list's count, which is on the wire even when the list is empty.
    // ⭐ Story 17.21: and EVERY list's count of the NEXT block's version (`lists::counts_wire_bytes` of its set: 24 B at version 0, 28 B at a version that adds a list), not a
    // constant of six: a template at a later version must not overshoot the cap by the counts of the lists it added.
    // Story 17.16: reserved term items (only while a re-key batch waits) are in the reserve too.
    let reserved = fixed + items.mechanism3_bytes() as u128 + reserved_term_bytes;
    // Story 14.8a: ONE fee-per-byte walk over both shapes (the pool charges each its own bytes); each selected payment goes to its own list.
    let selected = mempool.pool().select_for_block(cap, m, reserved);
    let payment_bytes: u128 = selected.iter().map(|p| u128::from(p.wire_size())).sum();
    let (mut payments, mut two_input_payments) = (Vec::new(), Vec::new());
    for p in selected {
        match p {
            AnyPayment::One(tx) => payments.push(tx.clone()),
            AnyPayment::Two(tx) => two_input_payments.push(tx.clone()),
        }
    }
    // Story 23.7: the further city items, into what the payments left. The walk is the same as above, so its first admitted item is the one already
    // counted in `used`; each later one is admitted only under the cap and only if its fee (`FEE_PRICE_PER_BYTE x size`, D-128) covers the marginal
    // width penalty it newly causes (the rational template's rule, H-7).
    if payments_wait {
        let mut used = reserved.saturating_add(payment_bytes);
        items = mempool.lane().select_for_block_where(items_budget, |taken, bytes| {
            if taken == 0 {
                return true;
            }
            let size = bytes as u128;
            let new_used = used.saturating_add(size);
            let marginal = phase1_math::width_penalty(new_used, m).saturating_sub(phase1_math::width_penalty(used, m));
            if new_used > cap || phase1_math::FEE_PRICE_PER_BYTE.saturating_mul(size) < marginal {
                return false;
            }
            used = new_used;
            true
        });
    }
    // Everything the template carries so far: the fixed bytes, the city items (all of them now), any reserved term items and the payments.
    let carried = fixed + items.mechanism3_bytes() as u128 + reserved_term_bytes + payment_bytes;
    let foundation_payments = select_foundation_last(
        mempool.lane(),
        state.tip_height()?.ok_or(AgcStateError::NotInitialised)?.saturating_add(1),
        carried,
        cap,
        m,
        budget.saturating_sub(items.mechanism3_bytes() as u128).saturating_sub(reserved_term_bytes),
    );
    // Story 10.2 (D-215): with no re-key waiting, the term decision's items, the very last list, into what is left of the same 5 % share and of the cap.
    let foundation_bytes: u128 = foundation_payments.iter().map(|p| p.wire_size() as u128).sum();
    let term_items = if rekey_waits {
        reserved_term
    } else {
        select_term_last(
            mempool.lane(),
            carried.saturating_add(foundation_bytes),
            cap,
            m,
            budget.saturating_sub(items.mechanism3_bytes() as u128).saturating_sub(foundation_bytes),
        )
    };
    let mut body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
        coinbase: Some(*coinbase),
        payments,
        awards: items.awards,
        stage_actions: items.stage_actions,
        cancels: items.cancels,
        foundation_payments,
        term_items,
        two_input_payments,
    };
    let (mut dropped, mut items_dropped, mut items_cut) = (0usize, 0usize, false);
    loop {
        match state.preview_body(&body, header_bytes) {
            Ok(preview) => {
                let AgcBlockBody { payments, awards, stage_actions, cancels, foundation_payments, term_items, two_input_payments, .. } = body;
                return Ok(AgcTemplate {
                    payments,
                    two_input_payments,
                    preview,
                    items: ItemSelection { awards, stage_actions, cancels, foundation_payments, term_items },
                    coinbase: *coinbase,
                    degraded_after: None,
                });
            },
            Err(e) => {
                // Story 14.8a: the blame is a position in BOTH lists (one-input first); the payment leaves its own list.
                if let Some(index) = state.blamed_payment(&e, body.payments.len(), body.two_input_payments.len()) {
                    if dropped < MAX_TEMPLATE_DROPS {
                        if index < body.payments.len() {
                            body.payments.remove(index);
                        } else {
                            body.two_input_payments.remove(index - body.payments.len());
                        }
                        dropped += 1;
                        continue;
                    }
                    // ⭐ DEGRADE, never fail closed (D-85 §7, F2): a chain that stops is strictly worse than a chain that earns less
                    // this round. At the bound the selection is the EMPTY one, and a coinbase-only block passes. Only if even that
                    // is refused is it an error.
                    log::warn!(
                        target: "agc::template",
                        "{dropped} payments were dropped from the template and the next selection was still refused ({e}); \
                         falling back to a coinbase-only template. The pool holds payments that cannot be mined."
                    );
                    let empty = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
                        coinbase: Some(*coinbase),
                        payments: Vec::new(),
                        awards: Vec::new(),
                        stage_actions: Vec::new(),
                        cancels: Vec::new(),
                        foundation_payments: Vec::new(),
                        term_items: Vec::new(),
                        two_input_payments: Vec::new(),
                    };
                    return match state.preview_body(&empty, header_bytes) {
                        Ok(preview) => Ok(AgcTemplate {
                            payments: Vec::new(),
                            two_input_payments: Vec::new(),
                            preview,
                            items: ItemSelection::default(),
                            coinbase: *coinbase,
                            degraded_after: Some(dropped),
                        }),
                        Err(fallback) => {
                            log::error!(
                                target: "agc::template",
                                "the coinbase-only fallback template was refused too ({fallback}); no template can be built"
                            );
                            Err(TemplateError::TooManyDrops { dropped, last: Box::new(fallback) })
                        },
                    };
                }
                // Story 10.2 (D-215): a refusal of the term decision's items (the very last list) drops THEM and nothing else: the lane keeps the run
                // for the next template, and a refusal that is the Foundation payments' own is judged below. A term item never costs the block its
                // payments, its Mechanism 3 items or the Foundation's payments.
                if matches!(e, AgcStateError::Foundation(FoundationStoreError::Term(_))) && !body.term_items.is_empty() {
                    // Story 17.16: RESERVED term items are not given up so fast. The Foundation's payments apply before them and spend the balance
                    // their fee comes from, so the payments go first. If the items are still refused (or no payment is carried), the template is
                    // built again with no reserve, so the space held for them is not left empty.
                    if rekey_waits {
                        if !body.foundation_payments.is_empty() {
                            log::warn!(
                                target: "agc::template",
                                "the reserved term items were refused behind the Foundation's payments ({e}); the template carries no \
                                 Foundation payment this round"
                            );
                            body.foundation_payments.clear();
                            continue;
                        }
                        log::warn!(
                            target: "agc::template",
                            "the reserved term items were refused ({e}); the template is built again without the re-key reserve"
                        );
                        return build_template_reserving(mempool, state, coinbase, header_bytes, max_item_drops, false);
                    }
                    log::warn!(
                        target: "agc::template",
                        "the term decision's items were refused ({e}); the template carries none this round"
                    );
                    body.term_items.clear();
                    continue;
                }
                // Story 8.7d (D-206): a refusal of the Foundation's payments (the last list) drops THEM and nothing else: it never costs the
                // block its ordinary payments or its Mechanism 3 items, and the director's queue stays in the lane for the next template.
                if matches!(e, AgcStateError::Foundation(_)) && !body.foundation_payments.is_empty() {
                    log::warn!(
                        target: "agc::template",
                        "the Foundation's payments were refused ({e}); the template carries none this round"
                    );
                    body.foundation_payments.clear();
                    continue;
                }
                // Story 2.20: an item the state refuses is dropped from the selection (the lane keeps it until the next revalidation),
                // so one item that can never be mined does not stop every block (the same rule as for a payment).
                if let (Some(blamed), true) = (blamed_item(&e, &body), items_dropped < max_item_drops) {
                    match blamed {
                        BlamedItem::Award(i) => {
                            body.awards.remove(i);
                        },
                        BlamedItem::Stage(i) => {
                            body.stage_actions.remove(i);
                        },
                        BlamedItem::Cancel(i) => {
                            body.cancels.remove(i);
                        },
                    }
                    items_dropped += 1;
                    continue;
                }
                // At the bound, ONCE: keep only what the refused pass had accepted before the blamed item (the lists are judged in
                // block order), so a set that is valid alone but not together still gets its head mined and the lane moves on.
                if let (Some(blamed), false) = (blamed_item(&e, &body), items_cut) {
                    match blamed {
                        BlamedItem::Award(i) => {
                            body.awards.truncate(i);
                            body.stage_actions.clear();
                            body.cancels.clear();
                        },
                        BlamedItem::Stage(i) => {
                            body.stage_actions.truncate(i);
                            body.cancels.clear();
                        },
                        BlamedItem::Cancel(i) => body.cancels.truncate(i),
                    }
                    items_cut = true;
                    log::warn!(
                        target: "agc::template",
                        "{items_dropped} Mechanism 3 items were dropped and the next was still refused ({e}); \
                         the template carries only the items accepted before it this round"
                    );
                    continue;
                }
                // Anything else while the body carries items and no PAYMENT is blamed (a refusal about the items as a whole: their byte
                // budget, a credit or fee sum, the entitlement; the item bound; or any other error the items may have caused): the items
                // go, the payments stay, and the build is tried again. If the error was never the items' it comes back on the retry and is
                // returned then, so this never hides a fault, and an item can never cost the block its payments.
                if carries_items(&body) {
                    log::warn!(
                        target: "agc::template",
                        "the Mechanism 3 items were refused as a whole or past {max_item_drops} drops ({e}); \
                         the template carries no items this round"
                    );
                    clear_items(&mut body);
                    continue;
                }
                // Story 10.2: with no item left to blame, the term decision's items (the very last list) are the first to go.
                if !body.term_items.is_empty() {
                    log::warn!(
                        target: "agc::template",
                        "the template was refused ({e}) and carries term decision items: it carries none this round"
                    );
                    body.term_items.clear();
                    continue;
                }
                // Story 8.7d: with no item left to blame, the Foundation's payments are the next to go.
                if !body.foundation_payments.is_empty() {
                    log::warn!(
                        target: "agc::template",
                        "the template was refused ({e}) and carries Foundation payments: it carries none this round"
                    );
                    body.foundation_payments.clear();
                    continue;
                }
                return Err(e.into());
            },
        }
    }
}

/// **Story 2.6g (D-103): `build_template` with bytes at both ends**, for the driver (`ChainModelDriver::build_template`, which
/// names no AGC type). `coinbase` is `pk (32 B) ‖ tag_field (32 B)`, the wire shape of `CoinbaseOutput`; the answer is the
/// template as an unmined block: the header shell the node derived (`AgcChainState::template_header`), the miner's coinbase and the
/// chosen payments, in the block's canonical encoding, with an EMPTY proof of work for the miner to fill in. Nothing in the
/// header besides the proof of work is the miner's to choose, so a miner who changes any other field makes a different block
/// (it fails `body_root` / `note_root`).
pub fn build_template_bytes<V: PaymentCheck, W: PaymentCheck>(
    mempool: &AgcMempool<V>,
    state: &mut AgcChainState<W>,
    coinbase: &[u8],
    header_bytes: usize,
    now_secs: u64,
) -> Result<DrivenTemplate, TemplateError> {
    if coinbase.len() != 32 + TAG_FIELD_LEN {
        return Err(AgcBlockError::CoinbaseFieldLength { field: "coinbase", expected: 32 + TAG_FIELD_LEN, found: coinbase.len() }.into());
    }
    let (pk, tag) = coinbase.split_at(32);
    let coinbase = CoinbaseOutput::from_slices(pk, tag)?;
    let template = build_template(mempool, state, &coinbase, header_bytes)?;
    let header = state.template_header(&template.preview, now_secs)?;
    let height = header.height;
    let mm_bytes = header.merge_mining_hash_for_network(state.network());
    let merge_mining_hash = <[u8; 32]>::try_from(mm_bytes.as_slice())
        .map_err(|_| AgcBlockError::CoinbaseFieldLength { field: "merge_mining_hash", expected: 32, found: mm_bytes.len() })?;
    // Story 19.11b: the template CARRIES what the node already uses to judge the block (the target the proof of work is held to, the aux-chain id).
    let target_difficulty = state.next_target_difficulty()?;
    let chain_id_bytes = state.aux_chain_id();
    let chain_id = <[u8; 32]>::try_from(chain_id_bytes.as_slice())
        .map_err(|_| AgcBlockError::CoinbaseFieldLength { field: "chain_id", expected: 32, found: chain_id_bytes.len() })?;
    // Story 2.20: the body is exactly what `build_template` previewed, items included. The preview and this body must never disagree.
    let block = AgcBlock::new(
        header,
        AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
            coinbase: Some(coinbase),
            payments: template.payments,
            awards: template.items.awards,
            stage_actions: template.items.stage_actions,
            cancels: template.items.cancels,
            foundation_payments: template.items.foundation_payments,
            term_items: template.items.term_items,
            two_input_payments: template.two_input_payments,
        },
    );
    Ok(DrivenTemplate {
        height,
        block_bytes: block.to_bytes()?,
        coinbase_amount: template.preview.coinbase_amount,
        degraded_after: template.degraded_after,
        target_difficulty,
        merge_mining_hash,
        chain_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A payment whose only relevant fields are its `seq` and its size (the lane stores what it is given; the state judges it).
    fn payment(seq: u64, fee: u64) -> FoundationPayment {
        FoundationPayment {
            seq,
            amount: phase1_math::COIN as u64,
            pk: [1; 32],
            tag_field: [0; TAG_FIELD_LEN],
            purpose: b"Lagos translation".to_vec(),
            fee,
            expiry_height: 10_000,
            signatures: vec![(0, [0; phase1_math::HYBRID_SIGNATURE_BYTES])],
        }
    }

    fn lane_with(n: u64) -> ItemLane {
        let mut lane = ItemLane::new();
        for seq in 0..n {
            // A fee far above the marginal width penalty anywhere under the cap (Story 23.4: a payment is about 8 KB now, and the penalty of its last
            // bytes at the cap is about 12 million; the 1,000,000 used before covered a payment of 169 B).
            lane.insert_foundation(payment(seq, 20_000_000), 0).expect("room in the lane");
        }
        lane
    }

    /// Story 17.19 (DW-566, P4 and P5): the template never selects a payment at or past its `expiry_height` at the block's height (one block earlier it
    /// is selected), and an expired payment ends the run: a later `seq` cannot go before it, so the template skips it too (the existing contiguity rule).
    /// (The lane's own eviction of an expired payment is `revalidate_foundation`, Story 12.9; `story_12_9_...` pins it.)
    #[test]
    fn lane_and_template_drop_an_expired_foundation_payment() {
        let m = phase1_math::MEDIAN_FLOOR_BYTES;
        let cap = 2 * m;
        let mut lane = ItemLane::new();
        let mut first = payment(0, 1_000_000);
        first.expiry_height = 50;
        lane.insert_foundation(first, 0).unwrap();
        lane.insert_foundation(payment(1, 1_000_000), 0).unwrap();
        let seqs = |h: u64| select_foundation_last(&lane, h, 1_000, cap, m, 15_000).iter().map(|p| p.seq).collect::<Vec<_>>();
        // The rate (1 a block since Story 17.16) takes the first of the run.
        assert_eq!(phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK, 1);
        assert_eq!(seqs(49), vec![0], "one block before the expiry: selected");
        assert!(seqs(50).is_empty(), "at the expiry: dropped, and the later seq cannot go before it");
        assert!(seqs(51).is_empty(), "past the expiry: dropped");
        assert!(seqs(u64::MAX).is_empty());
        // The other end: the later payment's expiry (10,000) is inside the window at 49, and a first one past the window is not offered.
        let window = phase1_math::FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS;
        let mut far = ItemLane::new();
        let mut p = payment(0, 1_000_000);
        p.expiry_height = 100 + window;
        far.insert_foundation(p, 0).unwrap();
        assert_eq!(select_foundation_last(&far, 100, 1_000, cap, m, 15_000).len(), 1, "exactly at the window's end");
        assert!(select_foundation_last(&far, 99, 1_000, cap, m, 15_000).is_empty(), "one past the window's end");
    }

    /// Story 8.7d (D-206): the Foundation's payments are chosen LAST, into what the ordinary payments left. At most the per-block rate,
    /// in `seq` order; none when the cap leaves too little (the ordinary payments were chosen first and are never touched);
    /// none past Mechanism 3's byte share; none whose fee does not cover the width penalty it newly causes; and a payment that does not
    /// fit ends the run (a later `seq` cannot go before it).
    #[test]
    fn the_foundation_payments_are_chosen_last_into_what_is_left() {
        let m = phase1_math::MEDIAN_FLOOR_BYTES;
        let cap = 2 * m;
        let size = payment(0, 0).wire_size() as u128;
        let lane = lane_with(3);
        // Plenty of room: the first one only (the rate, 1 a block since Story 17.16).
        let got = select_foundation_last(&lane, 100, 1_000, cap, m, 15_000);
        assert_eq!(got.iter().map(|p| p.seq).collect::<Vec<_>>(), vec![0]);
        // The ordinary payments filled the cap to within one byte of a payment: none, and nothing else is the Foundation's to take.
        assert!(select_foundation_last(&lane, 100, cap - size + 1, cap, m, 15_000).is_empty());
        // Room for exactly one: the first still goes.
        let got = select_foundation_last(&lane, 100, cap - size, cap, m, 15_000);
        assert_eq!(got.iter().map(|p| p.seq).collect::<Vec<_>>(), vec![0]);
        // Mechanism 3's share: the Foundation's bytes are inside it, so a share that cannot hold one payment takes none.
        assert!(select_foundation_last(&lane, 100, 1_000, cap, m, size - 1).is_empty());
        assert_eq!(select_foundation_last(&lane, 100, 1_000, cap, m, size).len(), 1);
        // Above the median a payment must cover the marginal width penalty (a rational template never shrinks its own coinbase).
        let mut poor = ItemLane::new();
        poor.insert_foundation(payment(0, 1), 0).unwrap();
        assert!(select_foundation_last(&poor, 100, m + 10_000, cap, m, 15_000).is_empty(), "a fee of 1 cannot pay a penalty");
        assert_eq!(select_foundation_last(&poor, 100, m - 10_000, cap, m, 15_000).len(), 1, "below the median there is no penalty");
        // Story 23.4: a payment paying exactly its fee floor no longer covers the penalty of the last bytes under the cap, so it waits for a block with room.
        let mut floor = ItemLane::new();
        let at_floor = u64::try_from(payment(0, 0).fee_floor()).unwrap();
        floor.insert_foundation(payment(0, at_floor), 0).unwrap();
        assert!(select_foundation_last(&floor, 100, cap - size, cap, m, 15_000).is_empty(), "the fee floor is under the penalty at the cap");
        assert_eq!(select_foundation_last(&floor, 100, 1_000, cap, m, 15_000).len(), 1, "with room it is taken");
    }

    /// Story 17.18: what the template subtracts. Nothing while the cap on the fee weight is far below the absolute ceiling (the header is not in
    /// the fee weight); near the ceiling, the declared header plus the Story 17.17 margin, which the whole block must leave room for.
    #[test]
    fn story_17_18_the_template_keeps_the_header_and_the_margin_out_of_the_ceiling_alone() {
        let ceiling = phase1_math::BLOCK_CEILING_BYTES;
        let floor_cap = phase1_math::max_block_bytes(phase1_math::MEDIAN_FLOOR_BYTES);
        for declared in [1usize, 1_000, MAX_DECLARED_HEADER_BYTES] {
            assert_eq!(template_fee_weight_cap(floor_cap, declared), floor_cap, "below the ceiling nothing is subtracted");
            let near = ceiling - declared as u128 - TEMPLATE_HEADER_MARGIN_BYTES as u128;
            assert_eq!(template_fee_weight_cap(ceiling, declared), near, "at the ceiling, the header and the margin are left");
            assert_eq!(template_fee_weight_cap(near, declared), near);
            assert_eq!(template_fee_weight_cap(near + 1, declared), near);
        }
        assert_eq!(TEMPLATE_HEADER_MARGIN_BYTES, 1_024, "the value did not move");
    }

    /// Story 10.2: the term decision's items are chosen LAST, into what the payments and the Foundation left: the cap and Mechanism 3's byte share bound
    /// the run (the first item that does not fit ends it, a later one does not jump the queue).
    #[test]
    fn the_term_items_are_chosen_last_inside_the_cap_and_the_share() {
        use crate::chain_storage::foundation::term::{TermDecisionChunk, TermEntry};
        let chunk = |index| {
            TermItem::Chunk(TermDecisionChunk {
                boundary_epoch: 300,
                index,
                entries: (0..10).map(|city| TermEntry::Rate { city, amount: 1 }).collect(),
                merkle_path: Vec::new(),
            })
        };
        let m = phase1_math::MEDIAN_FLOOR_BYTES;
        let cap = m; // up to the median there is no width penalty to pay
        let mut lane = ItemLane::new();
        lane.insert_term(chunk(0), 0).unwrap();
        lane.insert_term(chunk(1), 0).unwrap();
        let size = chunk(0).wire_len() as u128;
        // Room: both.
        assert_eq!(select_term_last(&lane, 1_000, cap, m, 15_000).len(), 2);
        // The ordinary payments filled the cap to within one byte of a chunk: none.
        assert!(select_term_last(&lane, cap - size + 1, cap, m, 15_000).is_empty());
        // Room for exactly one in the cap: the first only.
        assert_eq!(select_term_last(&lane, cap - size, cap, m, 15_000).len(), 1);
        // Mechanism 3's share: a share that holds one chunk takes one, one byte less takes none.
        assert_eq!(select_term_last(&lane, 1_000, cap, m, size).len(), 1);
        assert!(select_term_last(&lane, 1_000, cap, m, size - 1).is_empty());
    }
}
