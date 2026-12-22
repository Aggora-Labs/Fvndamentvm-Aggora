package keys

import (
	"os"
	"os/exec"
	"path/filepath"
	"testing"

	"agc.local/plonk/srs"
)

// Story 24.7a (D-909 section 2 item 2): the two keys of the cutover are made by the deterministic setup over the pinned Ignition points and are the same bytes
// in two SEPARATE PROCESSES. The test starts this very test binary twice, each as its own process, and each child makes both circuits' keys on a clean directory
// through the production path (`BuildFor`, the code `agc-plonk setup` calls); the parent compares every file of the two runs, byte for byte, and each with its pin in
// toolchain/pins.env and the verification key with the committed circuits/plonk/vk file. The server reproduces the same digests with the commands in
// circuits/plonk/results/setup-24-7a.txt.

const childEnv = "AGC_KEYS_CHILD_OUT"

// TestStory247aSetupChild is the child process: it does nothing unless the parent asked for it (the output directory is in the environment).
func TestStory247aSetupChild(t *testing.T) {
	out := os.Getenv(childEnv)
	if out == "" {
		return // a helper, not a test of its own: it does its work only as the child of TestStory247aTwoSetupsInTwoProcessesGiveEqualBytes
	}
	for name, c := range map[string]Circuit{"one": One, "two": Two} {
		a, err := BuildFor(c, srs.CRSDir(), pins(t))
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		if err := a.Write(filepath.Join(out, name)); err != nil {
			t.Fatal(err)
		}
	}
}

func TestStory247aTwoSetupsInTwoProcessesGiveEqualBytes(t *testing.T) {
	exe, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	var runs [2]string
	for i := range runs {
		runs[i] = t.TempDir()
		cmd := exec.Command(exe, "-test.run", "^TestStory247aSetupChild$", "-test.count=1")
		cmd.Env = append(os.Environ(), childEnv+"="+runs[i])
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("process %d: %v\n%s", i+1, err, out)
		}
	}
	pinnedFile, err := os.ReadFile(findPins(t))
	if err != nil {
		t.Fatal(err)
	}
	want := func(k string) string { return pinLine(t, string(pinnedFile), k) }
	for _, c := range []struct {
		name, stem, pk, vk string
	}{{"one", "agc_payment", "PLONK_PK_SHA256", "PLONK_VK_SHA256"}, {"two", "agc_payment2", "PLONK2_PK_SHA256", "PLONK2_VK_SHA256"}} {
		for _, ext := range []string{".ccs", ".pk", ".vk"} {
			x, err1 := os.ReadFile(filepath.Join(runs[0], c.name, c.stem+ext))
			y, err2 := os.ReadFile(filepath.Join(runs[1], c.name, c.stem+ext))
			if err1 != nil || err2 != nil || len(x) == 0 {
				t.Fatalf("%s%s: %v %v", c.stem, ext, err1, err2)
			}
			if FileSum(x) != FileSum(y) {
				t.Errorf("%s%s differs between the two processes: %s vs %s", c.stem, ext, FileSum(x), FileSum(y))
			}
			switch ext {
			case ".pk":
				if FileSum(x) != want(c.pk) {
					t.Errorf("%s: pk %s, pinned %s", c.name, FileSum(x), want(c.pk))
				}
			case ".vk":
				if FileSum(x) != want(c.vk) {
					t.Errorf("%s: vk %s, pinned %s", c.name, FileSum(x), want(c.vk))
				}
				committed, err := os.ReadFile(filepath.Join("..", "vk", c.stem+".vk"))
				if err != nil || FileSum(committed) != FileSum(x) {
					t.Errorf("%s: circuits/plonk/vk/%s.vk is not the key both processes made (%v)", c.name, c.stem, err)
				}
			}
			t.Logf("%s%s sha256 %s (both processes)", c.stem, ext, FileSum(x))
		}
	}
}

// pinLine is the value of KEY= in pins.env text.
func pinLine(t *testing.T, text, key string) string {
	t.Helper()
	for _, l := range splitLines(text) {
		if len(l) > len(key) && l[:len(key)+1] == key+"=" {
			return l[len(key)+1:]
		}
	}
	t.Fatalf("%s is not in pins.env", key)
	return ""
}

func splitLines(s string) []string {
	var out []string
	start := 0
	for i := 0; i < len(s); i++ {
		if s[i] == '\n' {
			out = append(out, s[start:i])
			start = i + 1
		}
	}
	return append(out, s[start:])
}
