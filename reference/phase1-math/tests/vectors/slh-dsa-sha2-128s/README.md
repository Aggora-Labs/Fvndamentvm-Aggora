# NIST ACVP vectors, SLH-DSA-SHA2-128s only (Story 23.1, D-844)

Used by `reference/phase1-math/tests/hybrid_signature.rs`, `hybrid_slh_half_matches_the_nist_acvp_vectors`.

**Source.** The National Institute of Standards and Technology (NIST), repository `https://github.com/usnistgov/ACVP-Server`, commit
`c719d09ba78c58c8a2083f0967c23fafb2e088bc` (committed 2026-12-01; fetched 2026-12-05), directory `gen-val/json-files/`.

**These files are modified.** On 2026-12-05 AGC cut each upstream file down to the SLH-DSA-SHA2-128s test groups (and, for sigGen, to
the deterministic groups), and rewrote the JSON with the script below. No value inside a kept group was changed. The hedged
(non-deterministic) sigGen groups are not vendored.

## Upstream files (sha256 of the bytes as downloaded)

All six also matched upstream's git blob id at that commit, and the script below rebuilt the six files here byte for byte
(checked again from a fresh download, 2026-12-05).

| upstream path | sha256 |
|---|---|
| `SLH-DSA-sigVer-FIPS205/prompt.json` | `42c00dcb860901b310ab6b3b3e25c6cb18d473306cb6a173a8675e93c88245ad` |
| `SLH-DSA-sigVer-FIPS205/expectedResults.json` | `f7a5744806df55bd603fbefc637f438756246f963cd5160c5596ec3c7919d3fe` |
| `SLH-DSA-sigGen-FIPS205/prompt.json` | `b261941fdb250fa3f8613a1109b344d40fc96907afc327b0517780b387d4ed8a` |
| `SLH-DSA-sigGen-FIPS205/expectedResults.json` | `4e0954ddcb751fd081ac46dcf96333cffb628ac6d1fcf1302804cd685b5cdeaf` |
| `SLH-DSA-keyGen-FIPS205/prompt.json` | `20a6614abc77fb6e9a6046727e07eddcd1d49bfad6d9b2cd6b8f01b5e05c2dc6` |
| `SLH-DSA-keyGen-FIPS205/expectedResults.json` | `d3f5ba0b5e729b1dfe7907ef8fd600b6318e98c2879baec73dbad8c1e55ad092` |

## Files here (the test pins these hashes too)

| file | sha256 | cases |
|---|---|---|
| `sigVer.prompt.json` | `22c6d11e06785f82e2339fba136944aa214594c8aab4bfd85ae40678aa373012` | 42: 14 external pure, 14 external pre-hash, 14 internal |
| `sigVer.expectedResults.json` | `09c5bd88880f1f54dc917d4fc3ac3c87aab6d911cfd65c58ebdf5816b901ef5f` | 42: 14 external pure, 14 external pre-hash, 14 internal |
| `sigGen.prompt.json` | `78a0a4c686ef05b0164212ecfed0e1bfdf24c4a73987c2dc3aae9d727f7094b3` | 26 deterministic: 7 external pure, 12 external pre-hash, 7 internal |
| `sigGen.expectedResults.json` | `0c726afff2c02873f79d1de92979f2ae85b69c27c03b07657f4e2f70f78295bb` | 26 deterministic: 7 external pure, 12 external pre-hash, 7 internal |
| `keyGen.prompt.json` | `f866ae7a8b18a52c8fa8414bffa217706b391a5a8566933e7c76127ec6990c6e` | 10 |
| `keyGen.expectedResults.json` | `dfb8af886b7be77cc16bf988831aecb379af797f452201ba0cc33efe89ee2634` | 10 |

## The script

Run as `python3 -I filter.py <directory holding the three upstream directories> <this directory>`.

```python
import json, sys
src, out = sys.argv[1], sys.argv[2]
for short, name in (("keyGen", "SLH-DSA-keyGen-FIPS205"), ("sigVer", "SLH-DSA-sigVer-FIPS205"), ("sigGen", "SLH-DSA-sigGen-FIPS205")):
    prompt = json.load(open(f"{src}/{name}/prompt.json"))
    expected = json.load(open(f"{src}/{name}/expectedResults.json"))
    keep = [g for g in prompt["testGroups"]
            if g["parameterSet"] == "SLH-DSA-SHA2-128s" and (short != "sigGen" or g["deterministic"] is True)]
    ids = {g["tgId"] for g in keep}
    prompt["testGroups"] = keep
    expected["testGroups"] = [g for g in expected["testGroups"] if g["tgId"] in ids]
    for kind, doc in (("prompt", prompt), ("expectedResults", expected)):
        with open(f"{out}/{short}.{kind}.json", "w", newline="\n") as f:
            f.write(json.dumps(doc, indent=1) + "\n")
```

## NIST's notice (kept intact, as it requires)

> NIST-developed software is provided by NIST as a public service. You may use, copy, and distribute copies of the software in any medium, provided that you keep intact this entire notice. You may improve, modify, and create derivative works of the software or any portion of the software, and you may copy and distribute such modifications or works. Modified works should carry a notice stating that you changed the software and should note the date and nature of any such change. Please explicitly acknowledge the National Institute of Standards and Technology as the source of the software.
>
> NIST-developed software is expressly provided "AS IS." NIST MAKES NO WARRANTY OF ANY KIND, EXPRESS, IMPLIED, IN FACT, OR ARISING BY OPERATION OF LAW, INCLUDING, WITHOUT LIMITATION, THE IMPLIED WARRANTY OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE, NON-INFRINGEMENT, AND DATA ACCURACY. NIST NEITHER REPRESENTS NOR WARRANTS THAT THE OPERATION OF THE SOFTWARE WILL BE UNINTERRUPTED OR ERROR-FREE, OR THAT ANY DEFECTS WILL BE CORRECTED. NIST DOES NOT WARRANT OR MAKE ANY REPRESENTATIONS REGARDING THE USE OF THE SOFTWARE OR THE RESULTS THEREOF, INCLUDING BUT NOT LIMITED TO THE CORRECTNESS, ACCURACY, RELIABILITY, OR USEFULNESS OF THE SOFTWARE.
>
> You are solely responsible for determining the appropriateness of using and distributing the software and you assume all risks associated with its use, including but not limited to the risks and costs of program errors, compliance with applicable laws, damage to or loss of data, programs or equipment, and the unavailability or interruption of operation. This software is not intended to be used in any situation where a failure could cause risk of injury or damage to property. The software developed by NIST employees is not subject to copyright protection within the United States.
