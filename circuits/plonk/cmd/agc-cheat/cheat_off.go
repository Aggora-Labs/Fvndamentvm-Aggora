//go:build !agc_cheat

package main

// The REAL build (no agc_cheat tag): there is no cheating prover, and run refuses to start (TestStory1820TheRealBuildHoldsNoCheatingProver).
const cheatBuild = false

func cheatReset() {}

func cheatRecord() (unsatisfied []int, dropped int64) { return nil, 0 }
