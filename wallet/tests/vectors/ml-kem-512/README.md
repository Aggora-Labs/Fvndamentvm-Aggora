# NIST ACVP vectors, ML-KEM-512 only (Story 24.7, D-848)

Used by `wallet/tests/story_24_7.rs`, `story_24_7_ml_kem_512_sizes_and_the_acvp_vectors` and `story_24_7_two_ml_kem_implementations_agree`.

**Source.** The National Institute of Standards and Technology (NIST), repository `https://github.com/usnistgov/ACVP-Server`, commit
`c719d09ba78c58c8a2083f0967c23fafb2e088bc` (fetched 2026-12-08), directory `gen-val/json-files/`.

**These files are modified.** On 2026-12-08 AGC cut each upstream file down to its ML-KEM-512 test groups and rewrote the JSON with the
script below. No value inside a kept group was changed.

## Upstream files (sha256 of the bytes as downloaded)

All four also matched upstream's git blob id at that commit.

| upstream path | sha256 |
|---|---|
| `ML-KEM-keyGen-FIPS203/prompt.json` | `41fba17a98bd1f1964b0aadc5ea0c719a25c2a147a953a8671e55a5008363fec` |
| `ML-KEM-keyGen-FIPS203/expectedResults.json` | `f88e02c023e01202529f4701fcfd81426ba6a074c0d2a64df044fbadf01e170f` |
| `ML-KEM-encapDecap-FIPS203/prompt.json` | `ace9bd00814c71c9b1043438533c28c81f57b880d795ff1ab0d0b5a5edc2f29d` |
| `ML-KEM-encapDecap-FIPS203/expectedResults.json` | `47709884b4d8b462f5fa7de8b5f88a06b9a774e223c55f32c004351c65fcf122` |

## Files here (the test pins these hashes too)

| file | sha256 | cases |
|---|---|---|
| `keyGen.prompt.json` | `389df2af8131b4d577b837b84097e7489932c713c482825bddb5f7a15d193176` | 25 (ML-KEM-512 keyGen) |
| `keyGen.expectedResults.json` | `e58c13ad7dc3b46068e55da83f6a3052fb0ddbe910ee29651dff7b44a00cc471` | 25 (ML-KEM-512 keyGen) |
| `encapDecap.prompt.json` | `a17b71ff8e0963b7bbd39ee30a3b56375fe5b42bf90b12528fae9ebc1a98461e` | 55: 25 encapsulation, 10 decapsulation, 10 decapsulation key check, 10 encapsulation key check |
| `encapDecap.expectedResults.json` | `b85495a1597cef60274a8262e01a0013a524f2ce8ea10c7880f14b31f4f2e650` | 55: 25 encapsulation, 10 decapsulation, 10 decapsulation key check, 10 encapsulation key check |

## The script

Run as `python3 -I filter.py <directory holding the two upstream directories> <this directory>`.

```python
import json, sys
src, out = sys.argv[1], sys.argv[2]
for short, name in (("keyGen", "ML-KEM-keyGen-FIPS203"), ("encapDecap", "ML-KEM-encapDecap-FIPS203")):
    prompt = json.load(open(f"{src}/{name}/prompt.json"))
    expected = json.load(open(f"{src}/{name}/expectedResults.json"))
    keep = [g for g in prompt["testGroups"] if g["parameterSet"] == "ML-KEM-512"]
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
