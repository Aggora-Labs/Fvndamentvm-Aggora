"""Story 20.23 (D-834): the planner and the pure judges of `restart_poison_legs.py`. OWED in the no-test window (written, never run). Starts nothing."""
import os
import re
import sys
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agc_attack as AT  # noqa: E402
import attack_keeper as AK  # noqa: E402
import hold_network as HN  # noqa: E402
import restart_poison_legs as RP  # noqa: E402

GOOD_POST = ("2 anchor peer(s) read from /d/agc_anchors.dat: they are dialled first\n"
             "standing restored from /d/agc_standing.dat: 3 proven, 2 banned, 1 boxed, 0 penalised address ranges (0 had run out)\n")


class Story2023Plan(unittest.TestCase):
    def test_story_20_23_the_plan_has_no_problem(self):
        self.assertEqual(RP.plan_problems(RP.plan(), tuple(AT.ATTACK_MATRIX_TIER)), [])

    def test_story_20_23_one_restart_leg_for_every_leg_of_the_tier_in_order(self):
        self.assertEqual([l["underlying"] for l in RP.plan() if l["kind"] == "restart"], list(AT.ATTACK_MATRIX_TIER))

    def test_story_20_23_the_eclipse_leg_is_manual_and_never_in_all(self):
        legs = RP.plan()
        self.assertEqual([l["name"] for l in legs if l["manual"]], ["eclipse-passive"])
        self.assertNotIn("eclipse-passive", RP.runnable_by_all(legs))

    def test_story_20_23_families_that_may_run_together_share_no_port(self):
        fams = list(RP.FAMILIES)
        for i, a in enumerate(fams):
            for b in fams[i + 1:]:
                self.assertFalse(set(RP.FAMILIES[a]["ports"]) & set(RP.FAMILIES[b]["ports"]), (a, b))

    def test_story_20_23_a_shared_port_or_a_missing_tier_leg_is_a_problem(self):
        legs = RP.plan()
        self.assertTrue(RP.plan_problems(legs[1:], tuple(AT.ATTACK_MATRIX_TIER)))
        saved = RP.FAMILIES["loopback"]["ports"]
        try:
            RP.FAMILIES["loopback"]["ports"] = saved + [29600]
            self.assertTrue(any("share ports" in p for p in RP.plan_problems(RP.plan(), tuple(AT.ATTACK_MATRIX_TIER))))
        finally:
            RP.FAMILIES["loopback"]["ports"] = saved

    def test_story_20_23_every_leg_states_its_pass_condition_and_memory(self):
        for l in RP.plan():
            self.assertTrue(l["pass_condition"] and l["memory_mb"] > 0 and l["command"].endswith(l["name"]), l["name"])


class Story2023Judges(unittest.TestCase):
    def test_story_20_23_restart_passes_on_anchors_standing_and_the_honest_tip(self):
        self.assertEqual(RP.restart_verdict(2, GOOD_POST, True, "aa", "aa"), ("pass", []))

    def test_story_20_23_restart_fails_each_clause_alone(self):
        self.assertIn("A", RP.restart_verdict(0, GOOD_POST.split("\n", 1)[1], True, "aa", "aa")[1][0][:1])
        self.assertEqual(RP.restart_verdict(0, GOOD_POST, False, "aa", "aa")[0], "fail")
        self.assertEqual(RP.restart_verdict(0, GOOD_POST + "the standing file was REFUSED whole", True, "aa", "aa")[0], "fail")
        self.assertEqual(RP.restart_verdict(0, GOOD_POST, True, "bb", "aa")[0], "fail")
        self.assertEqual(RP.restart_verdict(0, GOOD_POST, True, "aa", None)[0], "fail")

    def test_anchors_are_not_asked_of_a_link_that_never_lived_long_enough_and_everything_else_is(self):
        no_anchor = GOOD_POST.split("\n", 1)[1]
        self.assertEqual(RP.restart_verdict(0, no_anchor, True, "aa", "aa", anchors_due=False), ("pass", []))
        for bad in (("", True, "aa"), (no_anchor, False, "aa"), (no_anchor, True, "bb")):
            self.assertEqual(RP.restart_verdict(0, *bad, "aa", anchors_due=False)[0], "fail", bad)

    def test_a_node_that_only_kept_its_old_tip_on_disk_fails(self):
        late = RP.CFG["block_s"] + 0.1
        self.assertEqual(RP.restart_verdict(0, GOOD_POST, True, "aa", "aa", new_blocks=(3.0, 1.0)), ("pass", []))
        for blocks, words in (((None, 1.0), "mined while it was down"), ((3.0, None), "mined after its restart"), ((late, 1.0), "mined while it was down"),
                              ((3.0, late), "mined after its restart")):
            verdict, why = RP.restart_verdict(0, GOOD_POST, True, "aa", "aa", new_blocks=blocks)
            self.assertEqual((verdict, len(why)), ("fail", 1), blocks)
            self.assertIn(words, why[0])

    def test_story_20_23_bans_logged_before_the_kill_must_be_restored(self):
        none_banned = GOOD_POST.replace("2 banned, 1 boxed", "0 banned, 0 boxed")
        self.assertEqual(RP.restart_verdict(0, none_banned, True, "aa", "aa")[0], "pass")
        self.assertEqual(RP.restart_verdict(3, none_banned, True, "aa", "aa")[0], "fail")

    def test_only_a_ban_or_box_the_file_keeps_and_that_is_still_in_force_is_counted(self):
        end = "2026-12-23 22:41:30.000000000 [x] INFO  the last line\n"
        at = "2026-12-23 22:30:00.000000000 [x] "                                    # 690 s before the end
        for real in ("WARN  banning a peer for 7200s: ClaimNotMet", "WARN  banning a peer for 700.5s: BadPieces",
                     "WARN  peer 345b: no verified progress in 60s; it loses the sync gate and its claims read NotHeavier for 7200s (not a ban)"):
            self.assertEqual(RP.ban_box_lines(at + real + "\n" + end), 1, real)
            self.assertEqual(RP.ban_box_lines("2026-12-23 22:41:00.000000000 [x] " + real + "\n" + end), 0, "not saved yet: " + real)
        for other in ("WARN  banning a peer for 240s: StalledStream",                                   # it ran out before the kill
                      "INFO  Banning peer 345bd309 for 2h because: RPC status error: connection is closed",   # the network layer's: the peer database keeps it
                      "DEBUG Disconnecting new connection to banned peer '345bd309'",
                      "INFO  22:30 v6.0.0 localnet State: Listening Banned: 2 Messages (last 60s): 0",
                      "WARN  PINNED PEER 345b deserved a ban and was NOT banned (the operator pinned it): junk",
                      "INFO  standing restored from /d/agc_standing.dat: 1 proven, 0 banned, 0 boxed, 0 penalised address ranges (0 had run out)"):
            self.assertEqual(RP.ban_box_lines(at + other + "\n" + end), 0, other)

    def test_a_ban_that_runs_out_while_the_node_is_down_is_not_owed(self):
        pre = ("2026-12-23 22:30:00.000000000 [x] WARN  banning a peer for 700s: BadPieces\n"
               "2026-12-23 22:41:30.000000000 [x] INFO  the last line\n")
        back = "2026-12-23 22:41:{}.000000000 [agc::standing] INFO  standing restored from /d/f: 1 proven, 0 banned, 0 boxed, 0 penalised address ranges (1 had run out)"
        self.assertEqual(RP.ban_box_lines(pre, RP.restored_at(back.format("35"))), 1)
        self.assertEqual(RP.ban_box_lines(pre, RP.restored_at(back.format("45"))), 0)
        self.assertIsNone(RP.restored_at("2026-12-23 22:41:45.000000000 [x] INFO  nothing about it"))

    def test_the_words_of_a_ban_and_of_a_box_are_in_the_nodes_source(self):
        node = Path(__file__).resolve().parents[2] / "node"
        for path, words in (("base_layer/core/src/agc_service/ban_policy.rs", ('"banning a peer for {duration:?}: {class:?}"',)),
                            ("applications/agc_node/src/agc_peer_sync.rs", ("its claims read NotHeavier for {period:?} (not a ban)",)),
                            ("applications/agc_node/src/agc_standing.rs", ("standing restored from {}: {} proven, {} banned, {} boxed, {} penalised address ranges",))):
            source = (node / path).read_text(encoding="utf-8")
            for w in words:
                self.assertIn(w, source, path)

    def test_story_20_23_the_parsers_read_the_nodes_own_lines(self):
        self.assertEqual(RP.parse_anchors(GOOD_POST), 2)
        self.assertEqual(RP.parse_standing(GOOD_POST), {"proven": 3, "banned": 2, "boxed": 1, "ranges": 0})
        self.assertIsNone(RP.parse_standing("nothing"))

    def test_story_20_23_time_to_the_honest_chain_counts_from_the_honest_peer_being_reachable(self):
        self.assertEqual(RP.seconds_to_honest(100.0, 112.34), 12.3)
        self.assertIsNone(RP.seconds_to_honest(100.0, None))

    def test_story_20_23_poison_verdict_needs_the_tip_in_time_and_the_warning_when_asked(self):
        self.assertEqual(RP.poison_verdict(30.0, None, False)[0], "pass")
        self.assertEqual(RP.poison_verdict(RP.CFG["to_honest_s"] + 1, None, False)[0], "fail")
        self.assertEqual(RP.poison_verdict(None, None, False)[0], "fail")
        self.assertEqual(RP.poison_verdict(30.0, None, True)[0], "fail")      # the 181 s silence: no warning
        self.assertEqual(RP.poison_verdict(30.0, 10.0, True)[0], "pass")

    def test_story_20_23_eclipse_verdict_reads_a_missing_tip_and_a_five_fold_regression(self):
        ref = {"a1": 8.1, "a2": 8.2, "a3": 3.5}
        self.assertEqual(RP.eclipse_verdict({"a1": 8.0, "a2": 9.0, "a3": 4.0, "a4": 3.0}, ref)[0], "pass")
        self.assertEqual(RP.eclipse_verdict({"a1": None}, ref)[0], "fail")
        self.assertEqual(RP.eclipse_verdict({"a3": 20.0}, ref)[0], "fail")
        self.assertEqual(RP.eclipse_verdict({}, ref)[0], "fail")


class RestartReading(unittest.TestCase):
    """The two faults that left all fifteen restart legs `not_run`: the logs were compared as one text, and the network was gone before the node was read."""

    def setUp(self):
        d = tempfile.TemporaryDirectory(); self.addCleanup(d.cleanup); self.d = Path(d.name)

    def test_only_the_lines_after_the_mark_are_new_in_each_of_several_files(self):
        (self.d / "a.log").write_text("a1\n"); (self.d / "b.log").write_text("b1\n")
        text, marks = RP.snapshot_logs(self.d)
        self.assertEqual(RP.logs_since(self.d, marks), "")
        for f, t in (("a.log", "a2\n"), ("b.log", "b2\n")):
            with (self.d / f).open("a") as fh: fh.write(t)
        (self.d / "c.log").write_text("c1\n")
        self.assertEqual((text, RP.logs_since(self.d, marks)), ("a1\n\nb1\n", "a2\n\nb2\n\nc1\n"))

    def test_a_log_rolled_over_or_rewritten_gives_no_old_line_as_new(self):
        (self.d / "a.log").write_text("old\n"); (self.d / "b.log").write_text("a long old line\n")
        _, marks = RP.snapshot_logs(self.d)
        with (self.d / "a.log").open("a") as fh: fh.write("last\n")
        (self.d / "a.log").rename(self.d / "a.0.log"); (self.d / "a.log").write_text("fresh\n"); (self.d / "b.log").write_text("new\n")
        got = RP.logs_since(self.d, marks).split()
        self.assertEqual(sorted(got), ["fresh", "last", "new"])

    def test_a_teardown_waits_for_the_reader_and_never_for_ever(self):
        hold = self.d / "hold"; self.addCleanup(os.environ.pop, HN.HOLD_ENV, None)
        self.assertLess(HN.hold_network(0.01), 0.1)      # nobody asked
        os.environ[HN.HOLD_ENV] = str(hold); self.assertLess(HN.hold_network(0.01), 0.1)      # no attack came up
        hold.write_text("30"); threading.Timer(0.3, hold.unlink).start()
        self.assertTrue(0.2 <= HN.hold_network(0.01) < 5)
        hold.write_text("0.2"); self.assertTrue(0.2 <= HN.hold_network(0.01) < 5)


class History(unittest.TestCase):
    """The first real run failed all it could: the victim was killed seven minutes after it started, and a node saves no anchor before ten."""

    def setUp(self):
        d = tempfile.TemporaryDirectory(); self.addCleanup(d.cleanup); self.d = Path(d.name)

    def write(self, anchors, proven, banned=0):
        # as `encode` of agc_anchors.rs and of agc_standing.rs write them, with no rows
        (self.d / "agc_anchors.dat").write_bytes(b"AGC-ANCH" + bytes([1, 0x10, 32, anchors]) + bytes(8))
        (self.d / "agc_standing.dat").write_bytes(b"AGC-STND" + bytes([2, 0x10, 32]) + (1_798_000_000).to_bytes(8, "little")
                                                  + b"".join(n.to_bytes(4, "little") for n in (proven, banned, 0, 0)) + bytes(8))

    def test_both_files_are_read_and_a_missing_or_foreign_one_counts_as_none(self):
        self.assertEqual(HN.saved_history(self.d), (0, 0))
        self.write(2, 300, banned=7); self.assertEqual(HN.saved_history(self.d), (2, 300))
        (self.d / "agc_anchors.dat").write_bytes(b"something else, long enough"); (self.d / "agc_standing.dat").write_bytes(b"AGC-STND")
        self.assertEqual(HN.saved_history(self.d), (0, 0))

    def test_the_layout_is_the_node_s(self):
        src = RP.REPO / "node/applications/agc_node/src"
        for f, magic, head in (("agc_anchors.rs", "AGC-ANCH", "8 + 1 + 1 + 1 + 1;"), ("agc_standing.rs", "AGC-STND", "8 + 1 + 1 + 1 + 8 + 16;")):
            text = (src / f).read_text()
            self.assertIn(f'const MAGIC: &[u8; 8] = b"{magic}";', text); self.assertIn(f"const HEADER_BYTES: usize = {head}", text)
        minutes = int(re.search(r"MIN_UPTIME: Duration = Duration::from_secs\((\d+) \* 60\)", (src / "agc_anchors.rs").read_text()).group(1))
        self.assertGreater(RP.CFG["history_s"], minutes * 60 + 3 * RP.CFG["save_interval_s"])

    def test_the_wait_ends_when_both_are_saved_and_never_with_one(self):
        self.write(1, 0); self.assertIsNone(HN.wait_for_a_history(self.d, 0.05, 0.01))
        self.write(0, 1); self.assertIsNone(HN.wait_for_a_history(self.d, 0.05, 0.01))
        threading.Timer(0.2, self.write, (1, 1)).start()
        got = HN.wait_for_a_history(self.d, 10, 0.01); self.assertEqual((got["anchors"], got["proven"]), (1, 1))

    def test_the_wait_ends_when_the_connection_that_earns_it_is_gone(self):
        looks = iter([True, True, False])
        self.write(0, 1); t = time.monotonic(); self.assertIsNone(HN.wait_for_a_history(self.d, 60, 0.01, still=lambda: next(looks)))
        self.assertLess(time.monotonic() - t, 30)

    def test_a_proven_peer_is_waited_for_and_an_anchor_is_not_one(self):
        self.write(1, 0); self.assertEqual(HN.wait_for_a_proven_peer(self.d, 0.05, 0.01), 0)
        threading.Timer(0.2, self.write, (0, 3)).start(); self.assertEqual(HN.wait_for_a_proven_peer(self.d, 10, 0.01), 3)

    def test_the_victim_is_killed_only_after_it_saved_a_proven_peer(self):
        src = (RP.HERE / "restart_poison_legs.py").read_text(); body = src[src.index("def kill_and_restart("):]
        self.assertLess(body.index("HN.wait_for_a_proven_peer("), body.index('"KILL"')); self.assertLess(body.index("HN.wait_for_a_proven_peer("), body.index('"-KILL"'))

    def test_the_attack_is_up_at_the_kill_or_the_leg_did_not_run(self):
        src = (RP.HERE / "restart_poison_legs.py").read_text(); body = src[src.index("def kill_and_restart("):]
        gone = body.index("could not be started again")
        for before, after in (("keeper.keep()", gone), ("could not be started again", body.index('"KILL"')), ("could not be started again", body.index('"-KILL"')),
                              ('box["attack_share"] < CFG["attack_share"]', body.index('box["restarted"] = True'))):
            self.assertLess(body.index(before), after, before)

    def test_no_history_is_waited_for_unless_a_leg_asks(self):
        self.addCleanup(os.environ.pop, HN.HISTORY_ENV, None)
        self.assertEqual(HN.history_wanted_s(), 0); os.environ[HN.HISTORY_ENV] = "1200"; self.assertEqual(HN.history_wanted_s(), 1200)


class AttackKeeper(unittest.TestCase):
    DOCKER = ("docker", "run", "--rm", "--name", "agc-addr-hostile0", "img", "/agc/bin/agc_hostile_peer")
    TOOL = ("/x/release/examples/agc_hostile_peer", "--target-pubkey", "ab", "tip-flood")

    def test_what_is_an_attack(self):
        self.assertTrue(AK.is_attack(list(self.DOCKER), True)); self.assertTrue(AK.is_attack(list(self.TOOL), False))
        for argv, addr in (([], True), ([], False), (["docker", "run", "--name"], True), (["docker", "run", "--name", "agc-addr-honest", "img"], True), (["docker", "inspect", "--name", "x-hostile"], True),
                           (list(self.TOOL), True), (list(self.DOCKER), False), (["python3", "hostile_serve.py", "agc_hostile_peer"], False)):
            self.assertFalse(AK.is_attack(argv, addr), argv)

    def test_the_command_lines_are_read_from_proc(self):
        with tempfile.TemporaryDirectory() as d:
            for pid, argv in (("7", self.TOOL), ("8", ("bash",)), ("self", self.TOOL)):
                (Path(d) / pid).mkdir(); (Path(d) / pid / "cmdline").write_bytes(b"".join(a.encode() + b"\0" for a in argv))
            (Path(d) / "9").mkdir()      # ended while we looked: no cmdline
            self.assertEqual(AK.running(False, Path(d)), [self.TOOL])

    def test_what_is_gone_is_started_again_and_what_is_there_is_not(self):
        a, b, now, started = ("a",), ("b",), [], []
        k = AK.Keeper(True, now=lambda _: list(now), start=lambda argv: started.append(argv))
        self.assertFalse(k.up()); self.assertFalse(k.keep()); self.assertEqual(started, [])      # nothing was ever seen: nothing to start
        now[:] = [a, b]; self.assertTrue(k.up()); self.assertTrue(k.keep()); self.assertEqual(started, [])
        now[:] = [b]; self.assertTrue(k.keep()); self.assertEqual(started, [["a"]])
        now[:] = []; self.assertFalse(k.keep()); self.assertEqual(started, [["a"], ["a"], ["b"]])
        self.assertEqual((k.started_again, k.share_up()), (3, 0.5))

    def test_an_attacker_that_dials_again_is_counted_whether_it_was_let_in_or_not(self):
        self.assertEqual(AK.came_back(""), {"tries": 0, "let_in": 0})
        self.assertEqual(AK.came_back("tip-flood: armed\nkeep-attacking: ab is connected again\nkeep-attacking: cd was not let in: is connected again?\n"), {"tries": 2, "let_in": 1})

    def test_a_kept_attack_is_ended_when_the_hold_is_over_and_its_file_is_waited_for(self):
        self.addCleanup(os.environ.pop, HN.HOLD_ENV, None)
        with tempfile.TemporaryDirectory() as d:
            hold = Path(d) / "hold"; os.environ[HN.HOLD_ENV] = str(hold)
            p = subprocess.Popen(["sleep", "60"]); HN.KEPT.append(p)
            threading.Timer(0.3, hold.write_text, ("30",)).start(); threading.Timer(0.8, hold.unlink).start()
            self.assertTrue(0.7 <= HN.hold_network(0.05) < 5); self.assertIsNotNone(p.poll()); self.assertEqual(HN.KEPT, [])

    def test_a_real_process_is_started_and_ended(self):
        k = AK.Keeper(False, now=lambda _: []); k.commands = [("sleep", "60")]
        k.keep(); self.assertIsNone(k.ours[0].poll()); k.stop(); self.assertIsNotNone(k.ours[0].poll())


class EclipseRecord(unittest.TestCase):
    def test_the_record_is_the_one_the_run_names_and_an_old_or_missing_one_is_none(self):
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / "eclipse_16_17-x.json"
            f.write_text('{"eclipse": {"b": {"peer_sync_warnings": 27}}}')
            line, now = f"PASS (eclipse, 11 nodes). Result: {f}\n", f.stat().st_mtime
            self.assertEqual(RP.written_record(line, now)["eclipse"]["b"]["peer_sync_warnings"], 27)
            self.assertIsNone(RP.written_record(line, now + 60))
            self.assertIsNone(RP.written_record("FAIL: no line names a file\n", now))
            self.assertIsNone(RP.written_record("Result: /nowhere/x.json\n", now))


if __name__ == "__main__":
    unittest.main()
