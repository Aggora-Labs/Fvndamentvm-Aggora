//! Story 22.8 (D-836, D-911; DW-2138): **the wallet tells the truth about age and city, and hides the city where it credits nothing.** Since Story 24.7a a spend publishes `(city, owed)` per
//! input and nothing of its age; `owed` is 0 exactly when the note was received this epoch. `[CANDIDATE]`: nothing clears I-9. The tests claim the wallet's WORDS say what a spend
//! publishes and that a tuple which owes nothing publishes a drawn live city, never the user's, unless asked; they do not claim a payment cannot be linked.
//!
//! **No prover assets.** The builders, the selection and the wire encoding are the real ones; only the proof is a stand-in (as `tests/story_22_3.rs`): it reads the public inputs
//! out of the witness and returns 512 zero bytes. Where a draw must be repeatable a seeded `StdRng` goes through the `_with` seam; elsewhere the production draw (the operating
//! system's generator) runs. The CLI's own text is `tests/cli_send.rs::story_22_8_the_cli_says_the_city_is_drawn_when_the_note_owes_nothing`.
use rand::rngs::StdRng;
use rand::SeedableRng;
use wallet::city;
use wallet::hash::{tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::pair_pay::{build_payment_plonk_in_slot_with, select_pair_excluding, select_pair_with, BuiltPlonk};
use wallet::pair_state::Payer;
use wallet::plonk::prover::{PlonkProof, PlonkProve, Witness};
use wallet::send::{
    build_payment, draw_live_city, draw_live_city_from, fee_for_size, plan_sweep, plan_sweep_with, select_note_excluding, select_note_with, wire_size, Membership, PaymentRequest, SelectPolicy,
    SendError, SpendSettings, AGE_ZERO_WARNING, ROSTER_SIZE, TREE_DEPTH,
};
use wallet::term::{removed_cities, CityTerm, TermView};
use wallet::value::{preview, preview_with};

const COIN: u64 = 1_000_000_000;
const NET: agc_constants::Network = agc_constants::Network::LocalNet;
const EPOCH: u32 = 20;
const CITY: u32 = 12345;

// ---- a stand-in prover ----------------------------------------------------------------------------------------------------------------------------

struct StandIn {
    two: bool,
}

fn word(v: &serde_json::Value) -> Field {
    let s = v.as_str().expect("a quoted number");
    let mut out = [0u8; 32];
    if let Some(h) = s.strip_prefix("0x") {
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap();
        }
    } else {
        out[16..].copy_from_slice(&s.parse::<u128>().unwrap().to_be_bytes());
    }
    out
}

impl PlonkProve for StandIn {
    fn prove(&self, w: &Witness) -> Result<PlonkProof, SendError> {
        let v: serde_json::Value = serde_json::from_slice(w.as_bytes()).unwrap();
        let names: &[&str] = if self.two {
            &["root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"]
        } else {
            &["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"]
        };
        Ok(PlonkProof { proof: [0u8; 512], public_inputs: names.iter().map(|n| word(&v[*n])).collect() })
    }
}

// ---- a world ---------------------------------------------------------------------------------------------------------------------------------------

/// Notes by index (all the wallet's own but note 8): 0 900 coins age 17; 1 900 coins age 0; 2 and 3 300 coins age 0; 4 and 5 300 coins age 17; 6 an award key's 500 coins age 17;
/// 7 500 coins age 0 for the award key; 8 the same as 0 (a second old note).
struct Fx {
    h: Hasher,
    alice: Keys,
    bob: Keys,
    notes: Vec<Note>,
    memberships: Vec<(Field, Membership)>,
    award_pk: Field,
}

fn fx() -> Fx {
    let mut h = Hasher::new().unwrap();
    let (entropy, alice) = Keys::generate(NET, &mut h).unwrap();
    let (_, bob) = Keys::generate(NET, &mut h).unwrap();
    let award_secret = *Keys::award_secret(&entropy[..], NET, &[0x22; 32]).unwrap();
    let award_pk = h.pk(&award_secret).unwrap();
    let me = alice.address().pk;
    let mut notes = Vec::new();
    for (leaf, (pk, amount, stamp)) in [
        (me, 900, 3),
        (me, 900, EPOCH),
        (me, 300, EPOCH),
        (me, 300, EPOCH),
        (me, 300, 3),
        (me, 300, 3),
        (award_pk, 500, 3),
        (award_pk, 500, EPOCH),
        (me, 900, 3),
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = [0u8; 32];
        r[31] = 70 + leaf as u8;
        let mut n = Note::new(&mut h, pk, amount * COIN, r, stamp).unwrap();
        n.leaf_index = Some(leaf as u64);
        notes.push(n);
    }
    let mut zero = vec![[0u8; 32]];
    for l in 0..TREE_DEPTH {
        let z = zero[l];
        zero.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
    }
    let mut levels = vec![notes.iter().map(|n| n.commitment).collect::<Vec<_>>()];
    for l in 0..TREE_DEPTH {
        let prev = levels[l].clone();
        let mut next = vec![];
        for i in (0..prev.len()).step_by(2) {
            let right = prev.get(i + 1).copied().unwrap_or(zero[l]);
            next.push(h.sponge(&[tag("AGC/v1/node"), prev[i], right]).unwrap());
        }
        levels.push(next);
    }
    let memberships = notes
        .iter()
        .map(|n| {
            let (index, mut idx) = (n.leaf_index.unwrap(), n.leaf_index.unwrap() as usize);
            let mut path = vec![];
            for l in 0..TREE_DEPTH {
                path.push(levels[l].get(idx ^ 1).copied().unwrap_or(zero[l]));
                idx >>= 1;
            }
            (n.commitment, Membership { root: levels[TREE_DEPTH][0], index, path })
        })
        .collect();
    Fx { h, alice, bob, notes, memberships, award_pk }
}

impl Fx {
    fn look(&self) -> impl Fn(&Note) -> Option<Membership> {
        let ms = self.memberships.clone();
        move |n: &Note| ms.iter().find(|(c, _)| *c == n.commitment).map(|(_, m)| m.clone())
    }

    fn request(&self, amount: u64, epoch: u32) -> PaymentRequest {
        PaymentRequest { recipient: self.bob.pair_address().clone(), amount, city: CITY, epoch }
    }

    fn notes_at(&self, ix: &[usize]) -> Vec<Note> {
        ix.iter().map(|i| self.notes[*i].clone()).collect()
    }

    /// The default send of `notes` (one input when one covers, else two) under `settings`, the draws taken from `rng`.
    fn build(&mut self, notes: &[Note], amount: u64, epoch: u32, settings: &SpendSettings, rng: &mut StdRng) -> BuiltPlonk {
        let look = self.look();
        let req = self.request(amount, epoch);
        let (one, two) = (StandIn { two: false }, StandIn { two: true });
        build_payment_plonk_in_slot_with(&mut self.h, &self.alice, &mut Payer::new(), notes, &[], &look, &req, &one, &two, 0, settings, rng).expect("a payment is built")
    }
}

/// The `(city, owed)` of each tuple a built payment publishes, in the wire's order.
fn published(b: &BuiltPlonk) -> Vec<(u32, u64)> {
    match b {
        BuiltPlonk::One(p) => vec![(u32::from(p.statement.city), p.statement.owed)],
        BuiltPlonk::Two(p) => vec![(u32::from(p.statement.city_a), p.statement.owed_a), (u32::from(p.statement.city_b), p.statement.owed_b)],
    }
}

/// Every user-facing text the wallet builds for a spend and a sweep.
fn every_spend_text(f: &mut Fx) -> Vec<String> {
    let mut out: Vec<String> = [
        AGE_ZERO_WARNING,
        city::LINKABILITY_WARNING,
        city::OVERRIDE_WARNING,
        city::SMALL_CITY_WARNING,
        city::PUBLIC_FIELDS_LINE,
        city::DRAWN_UNLESS_OWED_NOTE,
        city::PUBLISHED_ANYWAY_NOTE,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // The sweep's two messages: the award note at its release epoch (age 0), and two epochs later.
    let (pk, note) = (f.award_pk, f.notes[6].clone());
    let at_release = plan_sweep(&[Note { stamp: EPOCH, ..note.clone() }], &[pk], EPOCH).unwrap();
    let later = plan_sweep(&[note], &[pk], EPOCH).unwrap();
    out.extend([at_release.message, later.message]);
    // The preview, for a spend that owes, one that owes nothing, and one that owes nothing under `--publish-my-city`.
    let fee = fee_for_size(wire_size());
    let own = f.notes_at(&[0]);
    let young = f.notes_at(&[1]);
    out.push(preview(&own, EPOCH, 100 * COIN, fee, 17, &[]).unwrap().render());
    out.push(preview(&young, EPOCH, 100 * COIN, fee, 17, &[]).unwrap().render());
    out.push(preview_with(&young, EPOCH, 100 * COIN, fee, 17, &[], &SpendSettings { publish_own_city: true, ..Default::default() }).unwrap().render());
    out.push(city::published_line(&[(5, 0), (6, 77)]));
    out
}

// ---- 1. the warning ----------------------------------------------------------------------------------------------------------------------------------

/// **The age-0 warning says what a spend of a note received this epoch publishes and what waiting would publish, and none of what it used to say.** Fails if the warning goes back to
/// saying waiting "avoids" a leak, to naming the age, the holding time or the creation epoch as published, or if it loses `publishes owed 0` (which `tests/send.rs` pins), the
/// drawn city, or the `received this epoch` that tells the reader what `owed 0` says publicly (D-911).
#[test]
fn story_22_8_the_age_zero_warning_says_what_waiting_publishes() {
    let w = AGE_ZERO_WARNING;
    assert!(w.contains("publishes owed 0"), "{w}");
    assert!(w.contains("received this epoch"), "{w}");
    assert!(w.contains("A city drawn at random is published with it"), "{w}");
    assert!(w.contains("--publish-my-city"), "{w}");
    assert!(w.contains("publish an owed above 0"), "waiting makes the payment publish an owed above 0: {w}");
    assert!(w.contains("narrows"), "{w}");
    for bad in ["avoids", "age of", "holding time", "how long", "creation epoch", "where that note came from"] {
        assert!(!w.contains(bad), "the warning must not say {bad:?}: {w}");
    }
    // The order the story asks for: the note was received this epoch, then what it publishes, then the city, then waiting.
    let at = |s: &str| w.find(s).unwrap();
    assert!(at("received this epoch") < at("publishes owed 0") && at("publishes owed 0") < at("drawn at random") && at("drawn at random") < at("Waiting"));
}

/// **No wallet string says that the age, the holding time or the creation epoch is public, or that waiting avoids or protects anything about where a note came from.** Fails if
/// any of the texts of a spend or a sweep goes back to a claim the cutover (Story 24.7a) made false, or if a sweep says "every spend looks alike" without naming the fields that do.
#[test]
fn story_22_8_no_wallet_string_says_the_age_or_the_holding_time_is_published() {
    let mut f = fx();
    let texts = every_spend_text(&mut f);
    // 7 constants + 2 sweep messages + 3 previews + 1 published line.
    assert!(texts.len() >= 13, "the texts collected: {}", texts.len());
    let affirmative = [
        "avoids",
        "avoid that",
        "protects you from",
        "age is public",
        "age is published",
        "age are public",
        "holding time is public",
        "holding time are public",
        "holding time is published",
        "how long the coin was held",
        "creation epoch is public",
        "creation epoch is published",
        "where that note came from",
        "where the note came from",
        "age of 0",
        "an age of",
    ];
    for t in &texts {
        let lower = t.to_lowercase();
        for bad in affirmative {
            assert!(!lower.contains(bad), "{bad:?} in: {t}");
        }
        if lower.contains("looks alike") {
            assert!(lower.contains("owed 0") && lower.contains("city"), "\"looks alike\" must name the fields: {t}");
        }
    }
    // The strings that DID say it are gone: the old city warning's words and the old sweep sentence.
    assert!(!city::LINKABILITY_WARNING.contains("how long the coin was held"));
    assert!(texts.iter().all(|t| !t.contains("Every spend that owes nothing looks alike, which is the point")));
}

/// **The documents quote the wallet's words, not their own.** Fails if `docs/wallet/wallet-ux.md` stops carrying `LINKABILITY_WARNING` or `PUBLIC_FIELDS_LINE` word for word, or still says
/// the holding time is public.
#[test]
fn story_22_8_the_docs_quote_the_wallets_city_warning_word_for_word() {
    let docs = include_str!("../../docs/wallet/wallet-ux.md");
    let flat: String = docs.lines().map(|l| l.trim_start_matches("> ").trim_start()).collect::<Vec<_>>().join("\n");
    assert!(flat.contains(city::LINKABILITY_WARNING), "docs/wallet/wallet-ux.md section 5.2 step 2 quotes LINKABILITY_WARNING exactly");
    assert!(flat.contains(city::PUBLIC_FIELDS_LINE), "docs/wallet/wallet-ux.md section 6.2 item 4 quotes PUBLIC_FIELDS_LINE exactly");
    assert!(!docs.contains("holding time are public"), "the old preview line is gone");
    assert!(!docs.contains("how long\n> the coin was held"), "the old city warning is gone");
}

// ---- 2. the city of a tuple that owes nothing ---------------------------------------------------------------------------------------------------

/// **A spend that owes nothing publishes a drawn city, a spend that owes publishes the chosen one.** 200 one-input builds of a note received this epoch: `owed` is 0 in each, the city
/// is on the roster, almost all 200 differ, and the chosen city is not published (it is no more likely than any other). Fails if the draw is dropped (the chosen city comes back every
/// time) or fixed. The SAME note one epoch later owes, and publishes the chosen city.
#[test]
fn story_22_8_an_age_zero_spend_publishes_a_drawn_city_and_owed_zero() {
    let mut f = fx();
    let notes = f.notes_at(&[1]);
    let look = f.look();
    let req = f.request(100 * COIN, EPOCH);
    let mut cities = std::collections::BTreeSet::new();
    let mut chosen = 0;
    for _ in 0..200 {
        let b = build_payment(&mut f.h, &f.alice, &mut Payer::new(), &notes, &[], &look, &req, &StandIn { two: false }).expect("a one-input payment");
        assert_eq!(b.statement.owed, 0, "a note received this epoch owes nothing");
        let c = u32::from(b.statement.city);
        assert!(c < ROSTER_SIZE);
        chosen += usize::from(c == CITY);
        cities.insert(c);
    }
    assert!(cities.len() >= 150, "200 draws from 28,414 cities are almost all different: {}", cities.len());
    assert!(chosen <= 5, "the chosen city is no more likely than any other: published {chosen} times");
    // One epoch later the same note owes, and the chosen city is published.
    let later = f.request(100 * COIN, EPOCH + 1);
    let b = build_payment(&mut f.h, &f.alice, &mut Payer::new(), &notes, &[], &look, &later, &StandIn { two: false }).expect("a payment");
    assert!(b.statement.owed > 0);
    assert_eq!(u32::from(b.statement.city), CITY);
}

/// **A spend that owes publishes the chosen city, in every shape.** An old note alone, and an old pair: every tuple carries the chosen city. Fails if the draw leaks into a tuple
/// that owes something (a city that would then be credited the wrong demurrage).
#[test]
fn story_22_8_a_spend_that_owes_publishes_the_chosen_city() {
    let mut f = fx();
    let mut rng = StdRng::seed_from_u64(1);
    let one = f.build(&f.notes_at(&[0]), 100 * COIN, EPOCH, &SpendSettings::default(), &mut rng);
    assert!(matches!(one, BuiltPlonk::One(_)));
    let two = f.build(&f.notes_at(&[4, 5]), 500 * COIN, EPOCH, &SpendSettings::default(), &mut rng);
    assert!(matches!(two, BuiltPlonk::Two(_)));
    for b in [one, two] {
        let tuples = published(&b);
        assert!(tuples.iter().all(|(city, owed)| *owed > 0 && *city == CITY), "{tuples:?}");
    }
}

/// **Each zero-owed tuple of a two-input payment draws on its own.** Two notes received this epoch: the two cities are the first two draws of the generator, in order; over 300
/// builds they differ in all but a handful. A pair of one note received this epoch and one older: the first is drawn, the other is the chosen city. With `--publish-my-city` both
/// are the chosen city. Fails if both tuples share one draw (as both shared the chosen city before this story) or if a tuple that owes is drawn.
#[test]
fn story_22_8_each_zero_owed_tuple_of_a_two_input_payment_draws_independently() {
    let mut f = fx();
    let settings = SpendSettings::default();
    // Two young notes: the draws are the generator's first two.
    let young = f.notes_at(&[2, 3]);
    let mut seeded = StdRng::seed_from_u64(7);
    let (first, second) = (draw_live_city_from(&mut StdRng::seed_from_u64(7), &[]).unwrap(), {
        let mut r = StdRng::seed_from_u64(7);
        let _ = draw_live_city_from(&mut r, &[]).unwrap();
        draw_live_city_from(&mut r, &[]).unwrap()
    });
    let b = f.build(&young, 500 * COIN, EPOCH, &settings, &mut seeded);
    assert!(matches!(b, BuiltPlonk::Two(_)), "no single 300-coin note covers 500");
    let tuples = published(&b);
    assert_eq!(tuples.iter().map(|t| t.1).collect::<Vec<_>>(), vec![0, 0]);
    assert_eq!((tuples[0].0, tuples[1].0), (first, second), "two draws, in the wire's order");
    let mut rng = StdRng::seed_from_u64(99);
    let mut differ = 0;
    for _ in 0..300 {
        let t = published(&f.build(&young, 500 * COIN, EPOCH, &settings, &mut rng));
        differ += usize::from(t[0].0 != t[1].0);
    }
    assert!(differ >= 295, "the two cities are two draws: {differ} of 300 differ");

    // One young, one old: the young tuple is drawn, the owing one is the chosen city.
    let mixed = f.notes_at(&[2, 4]);
    let t = published(&f.build(&mixed, 400 * COIN, EPOCH, &settings, &mut StdRng::seed_from_u64(7)));
    let (zero, owing): (Vec<(u32, u64)>, Vec<(u32, u64)>) = t.iter().copied().partition(|(_, owed)| *owed == 0);
    assert_eq!((zero.len(), owing.len()), (1, 1), "{t:?}");
    assert_eq!(zero[0].0, first, "the tuple that owes nothing takes the draw");
    assert_eq!(owing[0].0, CITY, "the tuple that owes takes the chosen city");

    // `--publish-my-city`: both tuples publish the chosen city.
    let own = SpendSettings { publish_own_city: true, ..Default::default() };
    for notes in [&young, &mixed] {
        let t = published(&f.build(notes, 400 * COIN, EPOCH, &own, &mut StdRng::seed_from_u64(7)));
        assert!(t.iter().all(|(c, _)| *c == CITY), "{t:?}");
    }
}

/// **The draw never names a removed city and is unbiased.** With every city removed but 400, 8,000 draws all fall in the 400 and each of them is seen about 20 times; with every
/// city removed it is refused by name; ids at or above the roster are ignored; `removed_cities` lists exactly what the node's answer says is removed. Fails if a removed city can be
/// drawn, if the draw is biased toward a few cities, or if the removed list is read wrongly.
#[test]
fn story_22_8_the_draw_never_names_a_removed_city_and_is_unbiased() {
    let keep: Vec<u32> = (0..400).map(|i| i * 71).collect();
    let removed: Vec<u32> = (0..ROSTER_SIZE).filter(|c| !keep.contains(c)).collect();
    assert_eq!(removed.len(), ROSTER_SIZE as usize - 400);
    let mut rng = StdRng::seed_from_u64(5);
    let mut counts = std::collections::BTreeMap::<u32, u32>::new();
    for _ in 0..8_000 {
        let c = draw_live_city_from(&mut rng, &removed).unwrap();
        assert!(keep.contains(&c), "{c} is removed");
        *counts.entry(c).or_default() += 1;
    }
    assert_eq!(counts.len(), 400, "each live city is drawn");
    assert!(counts.values().all(|n| (3..=45).contains(n)), "no city is drawn far from the mean of 20: {counts:?}");
    // The operating system's draw, over the same list.
    for _ in 0..50 {
        assert!(keep.contains(&draw_live_city(&removed)));
    }
    // No live city: refused by name.
    let all: Vec<u32> = (0..ROSTER_SIZE).collect();
    assert!(matches!(draw_live_city_from(&mut StdRng::seed_from_u64(1), &all), Err(SendError::NoLiveCity)));
    // Ids past the roster name no city and change nothing.
    let past = [ROSTER_SIZE, ROSTER_SIZE + 5, u32::MAX];
    assert_eq!(draw_live_city_from(&mut StdRng::seed_from_u64(3), &past).unwrap(), draw_live_city_from(&mut StdRng::seed_from_u64(3), &[]).unwrap());
    // The node's answer: its `removed` list, and a removal on `city` if the answer carries one (the wallet's own question never does).
    let view = TermView {
        tip_height: 10,
        tip_epoch: 1,
        term: 0,
        next_boundary: 300,
        epochs_to_boundary: 299,
        sealed: false,
        complete: false,
        named_for_removal: vec![],
        removed: vec![(5, 10), (3, 10), (5, 11)],
        city: Some(CityTerm { city: 9, annual_rate: 0, removed_epoch: Some(12), named_for_removal: false }),
    };
    assert_eq!(removed_cities(&view), vec![3, 5, 9]);
    let kept = TermView { city: Some(CityTerm { city: 9, annual_rate: 1, removed_epoch: None, named_for_removal: false }), ..view.clone() };
    assert_eq!(removed_cities(&kept), vec![3, 5]);
    assert!(removed_cities(&TermView { removed: vec![], city: None, ..view }).is_empty());
}

/// **A build made after a `CityRemoved` refusal never names the city the refusal named.** The first build draws city X from the whole roster; the node refuses it; the user's next
/// `send` (after Story 21.10's rule lets the held payment go) builds with the node's CURRENT removed list `[X]` and publishes X in none of 300 builds, even from the generator that
/// drew X the first time. (The refused file's hold on its note is Story 21.10's, `tests/story_21_17.rs`.) Fails if the removed list is ignored.
#[test]
fn story_22_8_a_city_removed_refusal_is_redrawn_on_the_next_build() {
    let mut f = fx();
    let young = f.notes_at(&[1]);
    let first = published(&f.build(&young, 100 * COIN, EPOCH, &SpendSettings::default(), &mut StdRng::seed_from_u64(11)));
    let x = first[0].0;
    assert_eq!(first[0].1, 0);
    let after = SpendSettings { removed: vec![x], ..Default::default() };
    // The same generator again, and 299 others.
    let mut cities = vec![published(&f.build(&young, 100 * COIN, EPOCH, &after, &mut StdRng::seed_from_u64(11)))[0].0];
    for s in 100..399 {
        cities.push(published(&f.build(&young, 100 * COIN, EPOCH, &after, &mut StdRng::seed_from_u64(s)))[0].0);
    }
    assert!(cities.iter().all(|c| *c != x && *c < ROSTER_SIZE), "the refused city is never drawn again");
}

/// **`--publish-my-city` publishes the chosen city on a spend that owes nothing.** Fails if the flag is ignored, or if it changes `owed`.
#[test]
fn story_22_8_publish_my_city_anyway_names_the_chosen_city_on_an_age_zero_spend() {
    let mut f = fx();
    let own = SpendSettings { publish_own_city: true, ..Default::default() };
    let t = published(&f.build(&f.notes_at(&[1]), 100 * COIN, EPOCH, &own, &mut StdRng::seed_from_u64(2)));
    assert_eq!(t, vec![(CITY, 0)]);
}

// ---- 3. the selection --------------------------------------------------------------------------------------------------------------------------------

/// **`--prefer-age-zero` takes a covering note received this epoch first; the default does not.** An old and a young note both cover: the default takes the old one (unchanged), the
/// flag the young one, and likewise for a pair. A shortfall, a note too old and the award-key exclusion behave as before under both. Fails if the class order is not reversed under
/// the flag, or if the default moved.
#[test]
fn story_22_8_prefer_age_zero_takes_the_age_zero_note_first_and_the_default_does_not() {
    let f = fx();
    let fee = fee_for_size(wire_size());
    let both = f.notes_at(&[0, 1]);
    assert_eq!(select_note_excluding(&both, EPOCH, 100 * COIN, fee, &[]).unwrap().index, 0, "the default: the older note");
    assert_eq!(select_note_with(&both, EPOCH, 100 * COIN, fee, &[], SelectPolicy::AgeOneFirst).unwrap().index, 0);
    let s = select_note_with(&both, EPOCH, 100 * COIN, fee, &[], SelectPolicy::AgeZeroFirst).unwrap();
    assert_eq!((s.index, s.age, s.owed), (1, 0, 0), "the flag: the note received this epoch");
    assert!(s.warning.is_none(), "the user asked for it: the warning is for the one who was not asked");
    assert!(select_note_excluding(&f.notes_at(&[1]), EPOCH, 100 * COIN, fee, &[]).unwrap().warning.is_some(), "the default warns when it is forced onto a young note");
    // Within a class the smallest covering note still wins: a second young note, smaller.
    let three = f.notes_at(&[0, 1, 2]);
    assert_eq!(select_note_with(&three, EPOCH, 100 * COIN, fee, &[], SelectPolicy::AgeZeroFirst).unwrap().index, 2, "the smallest covering note of age 0");
    assert_eq!(select_note_with(&three, EPOCH, 100 * COIN, fee, &[], SelectPolicy::AgeOneFirst).unwrap().index, 0);

    // A pair: four notes of 300 coins, two young (2, 3) and two old (4, 5); 500 needs two.
    let four = f.notes_at(&[2, 3, 4, 5]);
    let pair_fee = fee_for_size(wallet::pair_pay::two_input_len(true));
    let d = select_pair_excluding(&four, EPOCH, 500 * COIN, pair_fee, &[]).unwrap();
    assert_eq!((d.a, d.b), (2, 3), "indexes into the slice: the default takes the two old notes (4 and 5 of the fixture)");
    let pref = select_pair_with(&four, EPOCH, 500 * COIN, pair_fee, &[], SelectPolicy::AgeZeroFirst).unwrap();
    assert!(pref.age_a == 0 || pref.age_b == 0, "the flag takes a pair with a note received this epoch: {pref:?}");
    assert!(pref.warning.is_none() && d.warning.is_none());

    // Unchanged under both: a shortfall, a note too old, the exclusion of an award key.
    for policy in [SelectPolicy::AgeOneFirst, SelectPolicy::AgeZeroFirst] {
        assert!(matches!(select_note_with(&both, EPOCH, 5_000 * COIN, fee, &[], policy), Err(SendError::Insufficient { .. })), "{policy:?}");
        assert!(matches!(select_note_with(&f.notes_at(&[0]), 70_000, COIN, fee, &[], policy), Err(SendError::TooOld(_))), "{policy:?}");
        let with_award = f.notes_at(&[7, 1]);
        let s = select_note_with(&with_award, EPOCH, 100 * COIN, fee, &[f.award_pk], policy).unwrap();
        assert_eq!(s.index, 1, "an award note is never selected, whatever the policy ({policy:?})");
        assert!(matches!(select_pair_with(&f.notes_at(&[7, 6]), EPOCH, COIN, pair_fee, &[f.award_pk], policy), Err(SendError::Insufficient { .. })), "{policy:?}");
    }
}

// ---- 4. the preview and the sweep ----------------------------------------------------------------------------------------------------------------------

/// **A zero-owed payment's preview says it routes nothing to any city and that a city is drawn.** An owing spend's sentence is today's. Fails if the preview still says it routes 0 to
/// the chosen city (a city that is not published), or if the owing sentence moved.
#[test]
fn story_22_8_the_preview_says_a_zero_owed_payment_routes_nothing_and_names_a_drawn_city() {
    let f = fx();
    let fee = fee_for_size(wire_size());
    let young = preview(&f.notes_at(&[1]), EPOCH, 100 * COIN, fee, 17, &[]).unwrap();
    assert!(young.drawn && young.routes == 0);
    let text = young.render();
    assert!(!text.contains("routes 0") && !text.contains("this routes"), "{text}");
    assert!(text.contains("routes nothing to any city") && text.contains("drawn at random"), "{text}");
    assert!(text.contains(AGE_ZERO_WARNING), "the warning still follows: {text}");
    // `--publish-my-city`: the chosen city is named, as the one published.
    let own = preview_with(&f.notes_at(&[1]), EPOCH, 100 * COIN, fee, 17, &[], &SpendSettings { publish_own_city: true, ..Default::default() }).unwrap();
    assert!(!own.drawn);
    assert!(own.render().contains("the city you chose, 17, is published with it"), "{}", own.render());
    // An owing spend: today's sentence, to the chosen city.
    let old = preview(&f.notes_at(&[0]), EPOCH, 100 * COIN, fee, 17, &[]).unwrap();
    assert!(!old.drawn && old.routes > 0);
    assert_eq!(old.render(), format!("You own {}; this routes {} to city 17.", wallet::view::agc(old.you_own), wallet::view::agc(u128::from(old.routes))));
    // The preview follows the flag's selection: it names the note the builder will spend.
    let both = f.notes_at(&[0, 1]);
    assert_eq!(preview(&both, EPOCH, 100 * COIN, fee, 17, &[]).unwrap().note_index, 0);
    assert_eq!(preview_with(&both, EPOCH, 100 * COIN, fee, 17, &[], &SpendSettings { prefer_age_zero: true, ..Default::default() }).unwrap().note_index, 1);
}

/// **A sweep's city is drawn from the live cities.** 500 plans with 28,000 cities removed never name a removed one; `NoAwardNote` and the age and owed figures are as before; the
/// message names the city drawn. Fails if the sweep still draws from the whole roster.
#[test]
fn story_22_8_a_sweeps_city_is_drawn_from_the_live_cities() {
    let f = fx();
    let (pk, note) = (f.award_pk, f.notes[6].clone());
    let removed: Vec<u32> = (0..28_000).collect();
    for _ in 0..500 {
        let plan = plan_sweep_with(std::slice::from_ref(&note), &[pk], EPOCH, &removed).unwrap();
        assert!((28_000..ROSTER_SIZE).contains(&plan.city), "{} is removed", plan.city);
        assert_eq!((plan.note_index, plan.age), (0, EPOCH - 3));
        assert!(plan.owed > 0);
        assert!(plan.message.to_lowercase().contains(&format!("city {}", plan.city)), "{}", plan.message);
    }
    let young = Note { stamp: EPOCH, ..note.clone() };
    let plan = plan_sweep_with(&[young], &[pk], EPOCH, &removed).unwrap();
    assert_eq!((plan.age, plan.owed), (0, 0));
    assert!(plan.message.contains(&format!("owed 0 and city {}", plan.city)), "{}", plan.message);
    // Unchanged: no award note, and the old entry point.
    let plain = f.notes_at(&[0]);
    assert!(matches!(plan_sweep_with(&plain, &[pk], EPOCH, &removed), Err(SendError::NoAwardNote)));
    assert!(plan_sweep(&[note.clone()], &[pk], EPOCH).unwrap().city < ROSTER_SIZE);
    // Every city removed: refused by name, never a removed city.
    let all: Vec<u32> = (0..ROSTER_SIZE).collect();
    assert!(matches!(plan_sweep_with(&[note], &[pk], EPOCH, &all), Err(SendError::NoLiveCity)));
}

// ---- 5. the flags -------------------------------------------------------------------------------------------------------------------------------------

fn run(args: &[&str]) -> (bool, String, String) {
    use std::process::{Command, Stdio};
    let o = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", "/nonexistent/story-22-8.agcw", "--passphrase-stdin"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("the wallet binary runs");
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

/// **Each new flag is refused when given twice, is named in the usage text, and applies to `send` only.** Fails if the last of two copies silently wins (as `--city` once did) or a
/// flag is not documented where a user looks.
#[test]
fn story_22_8_the_two_new_flags_are_refused_twice_and_named_in_usage() {
    for flag in ["--prefer-age-zero", "--publish-my-city"] {
        let (ok, out, err) = run(&["send", flag, flag]);
        assert!(!ok && err.contains(&format!("{flag} given twice")), "{out} {err}");
        // Once, on a command that is not `send`, is refused by name.
        let (ok, _, err) = run(&["list", flag]);
        assert!(!ok && err.contains("apply only to send"), "{err}");
    }
    let (ok, _, usage) = run(&[]);
    assert!(!ok && usage.contains("--prefer-age-zero") && usage.contains("--publish-my-city"), "{usage}");
}
