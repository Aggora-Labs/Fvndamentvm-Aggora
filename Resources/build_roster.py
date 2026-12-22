#!/usr/bin/env python3
"""AGC's genesis city roster: the lean chain file, and how it is checked (D-806, D-807, D-808, D-809).

    python3 Resources/build_roster.py --verify              # check the committed file; write nothing (CI runs this)
    python3 Resources/build_roster.py [--source FILE]       # project the social layer's roster into the chain file

The roster is frozen at genesis and every city's zone is fixed at genesis (D-16; D-208 lets the
Foundation decide accrual per term within the ceiling), so this file is the most consequential input
in the project. Its bytes also seed the Foundation's permutation (mechanisms.md 6.4) and are pinned
in the genesis manifest.

WHAT THE CHAIN HOLDS, AND WHAT IT DOES NOT (D-807, the founder, 2026-11-13). The chain file carries only
what AGC needs about a city: its index, its identifier, its name, its country, where it is, its
population, its zone and its annual deposit. Everything else (where each city's boundary runs, the
places merged into it, the 30 km bands, the review that made the list, the UN and GeoNames working
files) belongs to the social layer, aggora.org, and lives OUTSIDE this repository, by default in
../../aggora-social-layer/roster-2026-11/ (its own PRIVATE repository); it never goes into this one.

THE RULE, in full (D-806 and D-808 for the cities, D-809 for zones and amounts; the founder, 2026-11-13):

  source     the social layer's roster-2026-11/city-roster.csv, pinned by its .sha256: every UN World
             Urbanization Prospects 2025 city (Degree of Urbanisation, >= 50,000) plus every GeoNames
             cities15000 place over 15,000 that is not part of one, reviewed country by country.
  cities     exactly 28,414 (D-808: D-806's 28,536 after the country-by-country conflict decisions)
  city_uid   the geonameid of a GeoNames town; 10,000,000,000 + the UN city code of a UN city.
             No geonameid reaches 10^10, so the two never collide.
  population the city's REGION population (D-809): its own area plus its 30 km band, every populated 1 km
             cell of the 2025 GHS-WUP grid given to the SMALLEST city of its own country within 30 km
             (the social layer's alloc_30km.csv, column `allocated`; the source roster's `region_population`).
  zone       >= 3,000,000 -> Z1      1,000,000..2,999,999 -> Z2     300,000..999,999 -> Z3
             100,000..299,999 -> Z4  below 100,000 -> Z5   (docs/mechanisms.md section 2 defines the ladder)
  amount     Z1 60,000  Z2 40,000  Z3 20,000  Z4 8,000  Z5 4,000  AGC/yr are the LADDER amounts; then D-843 (founder, 2026-11-28)
             re-allots them by country from the frozen World Bank snapshot allocation-inputs-worldbank.csv: a score
             (land/3 + 2 GDP/3) / population against the world, a multiplier 1/2 + 1/2 min(2, score), a cut that never
             reaches a country's first 2,000,000 AGC, then Rule B's ceiling (9 % x min(1, 1/2 + 1/2 land/population) of the
             new total; the excess is NOT minted); each city's amount is its ladder amount times its country's factor,
             rounded DOWN to a whole AGC. Computed over this file's zones and the inputs file alone, in exact fractions.
             docs/mechanisms.md section 2 DEFINES the rule; this file transcribes it.
  order      city_uid ascending. A pure integer sort: no locale, no case folding, no collation.
             A city's position in this file is its consensus index (0-based), and city_index says so.
  columns    city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year

             latitude/longitude are copied VERBATIM as strings from the source; never parsed to float
             and re-formatted, so the bytes never depend on a platform's float repr.

--verify needs nothing but this directory: it parses the committed file, checks every rule above that
the file itself can show, re-renders the parsed rows and requires the same bytes (one canonical form),
and checks the sha256 pin. When the social layer's source is present (on the machine that holds it) it
also re-projects the file from the source and requires the same bytes; elsewhere (CI, a fresh clone)
that leg is SKIPPED and says so.

Story 1.24 (2026-11-13) brought D-808 and D-809 into this file; Story 1.26 (2026-11-28) replaced D-809's flat 9 % cap by D-843.
The amount column is a consensus input, read by the chain per city.
"""
import argparse, collections, csv, hashlib, io, math, os, re, sys
from fractions import Fraction
from pathlib import Path

HERE = Path(__file__).parent
SOCIAL_DEFAULT = HERE.parent.parent/"aggora-social-layer"/"roster-2026-11"/"city-roster.csv"
BANDS  = ((3_000_000,"Z1"), (1_000_000,"Z2"), (300_000,"Z3"), (100_000,"Z4"), (0,"Z5"))   # D-809 ladder
ANNUAL = {"Z1":60_000, "Z2":40_000, "Z3":20_000, "Z4":8_000, "Z5":4_000}
COUNTRY_CAP = Fraction(9, 100)   # D-843: the MAXIMUM of Rule B's ceiling (mechanisms.md section 2, COUNTRY_CAP); the excess is not minted
ALLOCATION_WEIGHT_LAND = Fraction(1, 3)   # D-843 ALLOCATION_WEIGHTS (mechanisms.md section 2)
ALLOCATION_WEIGHT_GDP = Fraction(2, 3)
ALLOCATION_SCORE_MAX = Fraction(2)        # D-843 ALLOCATION_SCORE_MAX
ALLOCATION_ADJUSTMENT = Fraction(1, 2)    # D-843 ALLOCATION_ADJUSTMENT
ALLOCATION_CUT_PROTECTION = 2_000_000     # D-843 ALLOCATION_CUT_PROTECTION, AGC a year
INPUTS_FILE = "allocation-inputs-worldbank.csv"   # D-843 ALLOCATION_INPUTS
INPUTS_SHA256 = "f2cc0b0db1fb6ea89bceabefab1acc97c7d2d897566c7ec8d3df00e6517e6a19"   # D-843: frozen in mechanisms.md section 2 and the genesis manifest; a re-pinned sidecar cannot move it
UN_UID_BASE = 10_000_000_000
EXPECTED_CITIES = 28_414         # D-808
EXPECTED_ANNUAL = 236_732_605    # the genesis schedule's total = CITY_ACCRUAL_CEILING (D-208, D-843; was 229,836,200 under D-809)
FIELDS = ["city_index","city_uid","name","country_iso2","latitude","longitude",
          "population","zone","agc_per_year"]
ISO2 = re.compile(r"[A-Z]{2}\Z")
COORD = re.compile(r"-?[0-9]{1,3}(\.[0-9]+)?\Z")


def zone_of(pop: int) -> str:
    for floor, z in BANDS:
        if pop >= floor:
            return z
    raise AssertionError("unreachable: BANDS ends at 0")


# D-809's ladder at every floor, written out: a population on a floor is in the HIGHER zone (D-16), one below it in the lower.
LADDER_CASES = ((99_999, "Z5"), (100_000, "Z4"), (299_999, "Z4"), (300_000, "Z3"), (999_999, "Z3"),
                (1_000_000, "Z2"), (2_999_999, "Z2"), (3_000_000, "Z1"), (1, "Z5"), (10**9, "Z1"))


def ladder_errors() -> list[str]:
    """A self-test of `zone_of` on synthetic boundary populations, run on every --verify and every build."""
    return [f"zone_of({p:,}) is {zone_of(p)}, D-809 says {z}" for p, z in LADDER_CASES if zone_of(p) != z]


def source_path(arg) -> Path:
    if arg:
        return Path(arg)
    env = os.environ.get("AGC_SOCIAL_ROSTER")
    return Path(env) if env else SOCIAL_DEFAULT


def source_errors(src: Path) -> list[str]:
    pin = Path(str(src) + ".sha256")
    if not src.exists() or not pin.exists():
        return [f"{src} or its .sha256 is missing"]
    want = pin.read_text(encoding="utf-8").split()[0]
    got = hashlib.sha256(src.read_bytes()).hexdigest()
    return [] if want == got else [f"{src.name} hashes to {got}, its pin says {want}"]


def project(src: Path, inputs: dict) -> list[dict]:
    """The social layer's roster, reduced to the chain's columns."""
    out = []
    with open(src, newline="", encoding="utf-8") as fh:
        for r in csv.DictReader(fh):
            s, sid = r["source"], int(r["source_id"])
            uid = UN_UID_BASE + sid if s == "UN" else sid
            if int(r["city_uid"]) != uid:
                raise SystemExit(f"{src.name}: city_uid {r['city_uid']} does not follow the rule for {s} {sid}")
            pop = int(r["region_population"])
            out.append({"city_uid": uid, "name": r["name"], "country_iso2": r["country_iso2"],
                        "latitude": r["latitude"], "longitude": r["longitude"], "population": pop})
    out.sort(key=lambda r: r["city_uid"])           # the canonical order
    for i, r in enumerate(out):
        r["city_index"] = i
    for r, (z, a) in zip(out, allotment(out, inputs)):
        r["zone"], r["agc_per_year"] = z, a
    return out


def load_inputs(path: Path) -> dict:
    """The World Bank snapshot (D-843): {iso2: (population, land_km2, gdp_usd)}, each a Fraction parsed from its decimal
    text (never through float) or None where the World Bank has no value; the row `1W` is the World aggregate."""
    out = {}
    with open(path, newline="", encoding="utf-8") as fh:
        for r in csv.DictReader(fh):
            cc = r["country_iso2"]
            if cc in out:
                raise SystemExit(f"{path.name}: country {cc} appears twice")
            vals = tuple(Fraction(r[k]) if r[k] != "" else None for k in ("population", "land_km2", "gdp_usd"))
            if any(v is not None and v <= 0 for v in vals):
                raise SystemExit(f"{path.name}: country {cc} has a figure that is not positive")
            out[cc] = vals
    w = out.get("1W")
    if not w or None in w:
        raise SystemExit(f"{path.name}: the World row 1W is missing or incomplete")
    return out


def inputs_errors(path: Path) -> list[str]:
    pin = Path(str(path) + ".sha256")
    if not path.exists() or not pin.exists():
        return [f"{path} or its .sha256 is missing"]
    want = pin.read_text(encoding="utf-8").split()[0]
    got = hashlib.sha256(path.read_bytes()).hexdigest()
    return [] if want == got else [f"{path.name} hashes to {got}, its pin says {want}"]


def allotment(rows: list[dict], inputs: dict) -> list[tuple[str, int]]:
    """D-843: each row's (zone, amount). The ladder on its population gives the base amount S of each country; the score and
    multiplier raise or lower it (a cut never reaches the first 2,000,000); Rule B's ceiling holds a country at its share
    of the new total, the excess not minted; a floor to a whole AGC. Exact fractions throughout."""
    zones = [zone_of(r["population"]) for r in rows]
    base = collections.Counter()
    for r, z in zip(rows, zones): base[r["country_iso2"]] += ANNUAL[z]
    world = inputs["1W"]
    share = {}                                   # country -> (P, L, G) as shares of the world, None where missing
    for c in base:
        v = inputs.get(c)
        share[c] = tuple((x / w if x is not None else None) for x, w in zip(v, world)) if v else (None, None, None)
    def ceiling(c):                              # Rule B
        P, L, _ = share[c]
        if P is None or L is None: return COUNTRY_CAP
        return COUNTRY_CAP * min(Fraction(1), Fraction(1, 2) + Fraction(1, 2) * L / P)
    amount = {}
    for c, S in base.items():
        P, L, G = share[c]
        if P is None or L is None or G is None:
            amount[c] = Fraction(S); continue
        score = (ALLOCATION_WEIGHT_LAND * L + ALLOCATION_WEIGHT_GDP * G) / P
        k = ALLOCATION_ADJUSTMENT + ALLOCATION_ADJUSTMENT * min(ALLOCATION_SCORE_MAX, score)
        if k >= 1:
            amount[c] = S * k
        else:
            amount[c] = min(Fraction(S), Fraction(ALLOCATION_CUT_PROTECTION)) + max(Fraction(0), S - Fraction(ALLOCATION_CUT_PROTECTION)) * k
    capped = set()
    while True:
        room = 1 - sum(ceiling(c) for c in capped)
        if room <= 0:
            raise AssertionError("the capped countries' ceilings reach 100 %: Rule B cannot hold")
        total = sum(v for c, v in amount.items() if c not in capped) / room
        new = {c for c, v in amount.items() if c not in capped and v > ceiling(c) * total}
        if not new: break
        capped |= new
    final = {c: (ceiling(c) * total if c in capped else v) for c, v in amount.items()}
    factor = {c: final[c] / base[c] for c in base}
    return [(z, math.floor(ANNUAL[z] * factor[r["country_iso2"]])) for r, z in zip(rows, zones)]


def parse(text: str) -> list[dict]:
    """The committed chain file, read back with its integers as integers."""
    rows = list(csv.DictReader(io.StringIO(text, newline="")))
    for r in rows:
        for k in ("city_index", "city_uid", "population", "agc_per_year"):
            r[k] = int(r[k])
    return rows


def header_errors(text: str) -> list[str]:
    first = text.split("\n", 1)[0]
    want = ",".join(FIELDS)
    return [] if first == want else [f"header is {first!r}, expected {want!r}"]


def render(rows: list[dict]) -> str:
    buf = io.StringIO(newline="")
    w = csv.DictWriter(buf, fieldnames=FIELDS, lineterminator="\n", extrasaction="ignore")
    w.writeheader(); w.writerows(rows)
    return buf.getvalue()


def invariants(rows: list[dict], inputs: dict) -> list[str]:
    errs = []
    if len(rows) != EXPECTED_CITIES:
        errs.append(f"{len(rows)} cities, expected {EXPECTED_CITIES} (D-808)")
    ids = [r["city_uid"] for r in rows]
    if len(set(ids)) != len(ids):
        errs.append("city_uid is not unique")
    if ids != sorted(ids):
        errs.append("rows are not in ascending city_uid order")
    if [r["city_index"] for r in rows] != list(range(len(rows))):
        errs.append("city_index is not the row position (0-based)")
    # Every row must be distinguishable WITHOUT the city_uid (D-19's rule, kept).
    loc = [(r["name"], r["country_iso2"], r["latitude"], r["longitude"]) for r in rows]
    if len(set(loc)) != len(loc):
        errs.append("rows are not distinguishable by name+country+coordinates alone")
    total = sum(r["agc_per_year"] for r in rows)
    if total != EXPECTED_ANNUAL:
        errs.append(f"annual mint {total:,} != {EXPECTED_ANNUAL:,} (D-843)")
    errs += ladder_errors()
    # D-843 Rule B, after the floor: no country's final share above 9 % of the final total (the exact check, against each
    # country's own ceiling, is the recomputation below; a capped country lands just under its ceiling).
    shares = collections.Counter()
    for r in rows: shares[r["country_iso2"]] += r["agc_per_year"]
    for cc, v in sorted(shares.items()):
        if total and Fraction(v, total) > COUNTRY_CAP:
            errs.append(f"{cc}: {v:,} of {total:,} AGC is above the 9 % country cap (D-843)")
    for r, (z, a) in zip(rows, allotment(rows, inputs)):
        u = r["city_uid"]
        if r["zone"] != z or r["agc_per_year"] != a:
            errs.append(f"{u}: zone {r['zone']} / amount {r['agc_per_year']} do not follow D-843 (expected {z} / {a})"); break
        if r["population"] <= 0:
            errs.append(f"{u}: population {r['population']} is not positive"); break
        if not r["name"] or not ISO2.match(r["country_iso2"]):
            errs.append(f"{u}: empty name or country_iso2 not two capital letters"); break
        if not COORD.match(r["latitude"]) or not COORD.match(r["longitude"]) \
                or not -90 <= float(r["latitude"]) <= 90 or not -180 <= float(r["longitude"]) <= 180:
            errs.append(f"{u}: coordinates missing or out of range"); break
    return errs


def compare_to_committed(text: str, digest: str, out: Path) -> list[str]:
    """The claim both modes rest on: `text` IS the committed roster, byte for byte, and the pin records its hash."""
    errs = []
    sha_path = Path(str(out) + ".sha256")
    if out.exists():
        # read_bytes, not read_text: read_text would hide a CRLF checkout.
        if out.read_bytes() != text.encode("utf-8"):
            errs.append(f"{out} differs from the canonical rendering — not byte-for-byte reproducible")
    else:
        errs.append(f"{out} does not exist — nothing to verify against")
    if sha_path.exists():
        parts = sha_path.read_text(encoding="utf-8").split()
        recorded = parts[0] if parts else ""
        if recorded != digest:
            errs.append(f"{sha_path} records {recorded} but the file hashes to {digest}")
    else:
        errs.append(f"{sha_path} does not exist — nothing to verify against")
    return errs


def summary(rows: list[dict], digest: str) -> None:
    counts = collections.Counter(r["zone"] for r in rows)
    print(f"cities      : {len(rows):,}")
    for z in ("Z1","Z2","Z3","Z4","Z5"):
        print(f"  {z}        : {counts[z]:>6,} cities (ladder {ANNUAL[z]:>6,} AGC/yr each, before D-843)")
    print(f"annual mint : {sum(r['agc_per_year'] for r in rows):>12,} AGC/yr")
    print(f"sha256      : {digest}")


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--out", type=Path, default=HERE/"city-zone-roster.csv")
    p.add_argument("--source", help="the social layer's city-roster.csv (default $AGC_SOCIAL_ROSTER, else "
                                    "../../aggora-social-layer/roster-2026-11/city-roster.csv)")
    p.add_argument("--inputs", type=Path, default=HERE/INPUTS_FILE,
                   help="the World Bank snapshot (D-843), pinned by its .sha256 (default Resources/allocation-inputs-worldbank.csv)")
    p.add_argument("--verify", action="store_true", help="check only; write nothing")
    a = p.parse_args()
    src = source_path(a.source)
    ierrs = inputs_errors(a.inputs)
    if ierrs:
        print("FAILED:"); [print("  allocation inputs: " + e) for e in ierrs]; return 1
    inputs = load_inputs(a.inputs)

    if not a.verify:
        errs = source_errors(src)
        if errs:
            print("FAILED:"); [print("  " + e) for e in errs]; return 1
        rows = project(src, inputs)
        text = render(rows)
        digest = hashlib.sha256(text.encode("utf-8")).hexdigest()
        errs = invariants(rows, inputs)
        summary(rows, digest)
        if errs:
            print("\nFAILED:"); [print("  " + e) for e in errs]; return 1
        a.out.write_text(text, encoding="utf-8")
        Path(str(a.out) + ".sha256").write_text(f"{digest}  {a.out.name}\n", encoding="utf-8")
        print(f"\ninvariants OK\nwrote {a.out} and {a.out.name}.sha256")
        return 0

    # --verify: the committed file alone.
    if not a.out.exists():
        print(f"FAILED:\n  {a.out} does not exist — nothing to verify"); return 1
    committed = a.out.read_bytes().decode("utf-8")
    errs = header_errors(committed)
    rows = parse(committed) if not errs else []
    text = render(rows) if rows else ""
    digest = hashlib.sha256(a.out.read_bytes()).hexdigest()
    if rows:
        errs += invariants(rows, inputs)
        errs += compare_to_committed(text, digest, a.out)
        summary(rows, digest)
    # The inputs are frozen by D-843 at one sha256 (mechanisms.md section 2, the genesis manifest): a sidecar re-pinned beside an edited
    # file satisfies inputs_errors, never this. Reported with the recomputation's own errors, so both names appear.
    got_inputs = hashlib.sha256(a.inputs.read_bytes()).hexdigest()
    if got_inputs != INPUTS_SHA256:
        errs.append(f"{a.inputs.name} hashes to {got_inputs}, not the frozen ALLOCATION_INPUTS {INPUTS_SHA256} (D-843)")
    # The projection leg: only where the social layer's source is.
    if src.exists():
        serrs = source_errors(src)
        if serrs:
            errs += serrs
        elif render(project(src, inputs)) != committed:
            errs.append(f"re-projecting {src} does not give the committed {a.out.name}")
        else:
            print(f"projection  : re-projected from {src}: identical")
    else:
        print(f"projection  : SKIPPED (the social layer's source is not on this machine: {src})")
    if errs:
        print("\nFAILED:")
        for e in errs: print("  " + e)
        return 1
    print("\ninvariants OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
