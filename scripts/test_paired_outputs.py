"""Negative controls for the release comparator."""
import json
import runpy
import unittest
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
builder = runpy.run_path(str(ROOT / 'scripts/build-verification-report.py'))
build = builder['build_row']


class ComparatorTest(unittest.TestCase):
    def test_per_engine_rules_are_exact_and_scoped(self):
        import copy
        from paired_outputs import matches
        rows = json.loads((ROOT / "verify/evidence/conversion-ledger.json").read_text())["rows"]
        remap = "module-boundary-reader-writer-remap"
        for key in ("bbolt-test-164", remap):
            row = next(r for r in rows if r["id"] == key)
            digest = json.loads((ROOT / row["inputs"]["dataset"]).read_text())["sha256"]
            def sample(engine):
                if key == remap:
                    return [{"sequence": 0, "op": "reader-writer-remap", "status": "OK",
                             "observable": {"trace": [engine == "rust", "old", 1048576]}}]
                events = []
                for backend in ("array", "hash"):
                    for op in (backend, "init 5 6 8", "save 0", backend, "read 0", "init"):
                        free = [] if op in (backend, "init") else [5, 6, 8]
                        stale = backend == "hash" and op == "init" and engine == "go"
                        state = dict(allocs={}, pending={}, count=len(free), free=free,
                                     cached=[5, 6, 8] if stale else free)
                        if op == "save 0":
                            state["data"] = ("070000000000000010000300000000000500000000000000"
                                             "06000000000000000800000000000000")
                        events.append(dict(sequence=len(events), op=op, status="OK", observable=state))
                return events
            pair = {side: dict(id=key, dataset_sha256=digest, mode="semantic-event",
                               output=sample(side)) for side in ("go", "rust")}
            def accepted(value):
                return matches(value, key, digest, "semantic-event")
            self.assertTrue(accepted(pair))
            self.assertEqual(builder["observation_coverage"]({"rows": [row]}, {key: pair})["per_engine"], [key])
            for side in pair:
                other = "go" if side == "rust" else "rust"
                self.assertFalse(accepted({side: pair[side]}))
                self.assertFalse(accepted({side: pair[side], other: pair[side]}))
                for i in range(len(pair[side]["output"])):
                    bad = copy.deepcopy(pair)
                    bad[side]["output"][i]["observable"]["unexpected"] = True
                    self.assertFalse(accepted(bad))
                bad = copy.deepcopy(pair)
                bad[side]["output"].pop()
                self.assertFalse(accepted(bad))
            changed = {side: dict(v, dataset_sha256="new") for side, v in pair.items()}
            self.assertFalse(matches(changed, key, "new", "semantic-event"))
            if key == remap:
                pair["go"]["output"][0]["observable"]["trace"][0] = 0
                self.assertFalse(accepted(pair))

    def test_initial_write_requires_skip_and_both_real_retries(self):
        check = builder["initial_write_pair"]
        events = [{"Action": action, "Test": "TestOpen_MetaInitWriteError",
                   "Package": "go.etcd.io/bbolt", "Output": "db_test.go:424: pending"}
                  for action in ("run", "output", "skip")]
        traces = {"go": [9, 0, 16384], "rust": [9, 0, 16384]}
        ledger = json.loads((ROOT / "verify/evidence/conversion-ledger.json").read_text())
        pair = check(ledger, events, traces)
        self.assertEqual(pair["go"]["output"], pair["rust"]["output"])
        for bad in (events[:-1], events[1:], [], [events[0], events[2]]):
            with self.assertRaises(ValueError):
                check(ledger, bad, traces)
        for side in ("go", "rust"):
            for bad in (None, [9, 0], [9, 1, 16384], [9, 0, 0], [0, 0, 16384], [9, False, 16384]):
                with self.assertRaises(ValueError):
                    check(ledger, events, {**traces, side: bad})

    def test_pinned_inventory_qualifies_repeated_names(self):
        raw = "a_test.go:func TestMain(m *testing.M) {\nb_test.go:func TestMain(m *testing.M) {"
        rows = [{"reference": {"path": path, "entry": "TestMain", "parity_row": i}}
                for i, path in enumerate(["a_test.go", "b_test.go"], 1)]
        check = builder["validate_reference_inventory"]
        check(rows, raw)
        for bad in (rows[:1], [rows[0], rows[0]], rows + rows[:1]):
            with self.assertRaises(ValueError):
                check(bad, raw)
        with self.assertRaises(ValueError):
            check(rows, raw.replace("b_test.go", "c_test.go"))

    def test_native_logs_require_fault_and_complete_subcases(self):
        for log in ("", "PASS\nEND 0", "flakey v1.5.0\n--- PASS: TestBasic\nEND 0"):
            with self.assertRaises(ValueError):
                builder["power_cases"].native_traces(log)

    def test_recovery_rejects_partial_or_missing_generations(self):
        for trace in ([], [[0, 4, 10]], [[0, 5, 9]], [[1, 5, 10]]):
            with self.assertRaises(ValueError):
                builder["power_cases"].validate_schedule("TestDropWritesExt4", trace)
        with self.assertRaises(ValueError):
            builder["power_cases"].validate_schedule("TestRestartFromPowerFailureXFS", [[0, 5, 10]])

    def test_linux_gate_rejects_exit_zero_without_dispatch(self):
        with self.assertRaises(ValueError):
            builder["power_cases"].validate_gate([[0, "", []]] * 3, ["TestBasic"])


    def test_concurrency_requires_all_workers(self):
        for name in ("TestConcurrentGenericReadAndWrite", "TestConcurrentRepeatableRead",
                     "TestDB_Concurrent_WriteTo_and_ConsistentRead"):
            with self.assertRaises(ValueError):
                builder["validate_concurrency"](name, [[]])

    def test_storage_rejects_truncated_and_wrongly_typed_events(self):
        for name, (size, kind) in builder["STORAGE_CASES"].items():
            sample = {str: "value", int: 1, bool: True}[kind]
            builder["validate_storage"](name, [sample] * size)
            for values in ([sample] * (size - 1), [None] * size):
                with self.assertRaises(ValueError):
                    builder["validate_storage"](name, values)

    def test_fault_probe_requires_failed_attempt_and_retry(self):
        for event in ([], [False, 1], [True], [True, None]):
            with self.assertRaises(ValueError):
                builder["validate_fault"](event)

    def test_replay_requires_every_observation(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "trace"
            one = "[0,0,0,0]\n"
            two = one + "[1,1,8,42,0,1,8,42]\n"
            path.write_text(two)
            self.assertEqual([1, 2], [n for n, _ in builder["replay_trace"](path, 2, 1)])
            for data in ("", one, one + one, two + "[2,0,0,0]\n", one + "[1,0,1,1]\n",
                         one + "[1,0,0,0,0]\n", one + "[1,1,0,0]\n", "[]\n[]\n"):
                path.write_text(data)
                with self.assertRaises(ValueError):
                    builder["replay_trace"](path, 2, 1)

    def test_module_traces_require_both_generations_and_timeout(self):
        validate = builder["validate_boundary"]
        for case, trace in [
            ("recovery-single-valid-meta", [[2, "0"]]),
            ("cross-process-lock", "DatabaseNotOpen"),
            ("copy-write-to-inventory", ["0001", "0001"]),
        ]:
            with self.assertRaises(ValueError):
                validate(case, trace)

    def test_page_checks_reject_missing_diagnostics_and_invalid_scope(self):
        validate = builder["validate_pages"]
        for entry, trace in [
            ("TestTx_RecursivelyCheckPages_CorruptedLeaf", ["bad"]),
            ("TestTx_Check_CorruptPage", [["bad"]]),
            ("TestTx_Check_WithNestBucket", [0, []]),
            ("TestFindPathsToKey", [[[7]], "0460", "0499"]),
            ("TestRevertMetaPage", []),
        ]:
            with self.assertRaises(ValueError):
                validate(entry, trace)

    def test_namespace_traces_reject_partial_or_misdelivered_data(self):
        validate = builder["validate_namespace"]
        plan = builder["namespace_inputs"]()
        keys = [sorted(group) for group in plan["keys"]]
        validate(plan, "TestManyDBs", keys)
        keys[0] = keys[1]
        for entry, trace in [
            ("TestManyDBs", keys),
            ("TestTx_MoveBucket", []),
            ("TestBucket_MoveBucket_DiffTx", ["TxNotWritable"]),
            ("TestBucket_MoveBucket_DiffDB", "BucketNotFound"),
        ]:
            with self.assertRaises(ValueError):
                validate(plan, entry, trace)

    def test_lifecycle_rejects_partial_runs(self):
        validate = builder["validate_lifecycle"]
        for entry, trace in [
            ("TestOpen_MultipleGoroutines", [30] * 29),
            ("TestDB_Close_PendingTx_RW", {"early": False}),
            ("TestMethodPage", ["ok", "ok"]),
        ]:
            with self.assertRaises(ValueError):
                validate(entry, trace)

    def test_batch_traces_must_capture_all_writes_and_rollback(self):
        validate = builder["validate_batch"]
        for entry, trace in [
            ("TestDB_Batch_Panic", 1),
            ("TestDB_BatchFull", {"found": [True, True], "early": False}),
            ("BenchmarkDBBatchSingle", {"rows": [[1, "filler"]] * 1000,
                                        "empty": True, "restored": 1000}),
        ]:
            with self.assertRaises(ValueError):
                validate(entry, trace)

    def test_node_traces_require_complete_pages_and_groups(self):
        validate = builder["validate_node"]
        for entry, trace in [
            ("TestNode_put", [["foo", "3", 2]]),
            ("TestNode_read_LeafPage", {"leaf": True, "records": []}),
            ("TestNode_write_LeafPage", {"leaf": True, "records": [["a", "b", 0]] * 3}),
            ("TestNode_split", {"parent": True, "groups": [[]]}),
            ("TestNode_split_MinKeys", {"parent": 0, "groups": [["a", "b"]]}),
        ]:
            with self.assertRaises(ValueError):
                validate(entry, trace)

    def test_statistics_reject_missing_or_malformed_counters(self):
        validate = builder["validate_stats"]
        for bad in [None, [], [1] * 11, [1] * 13, [False] * 12]:
            with self.assertRaises(ValueError):
                validate("TestTxStats_add", bad)
        validate("TestTxStats_add", [1] * 12)
        validate("TestDBStats_Sub", [7, 14])


    def test_freelist_traces_require_both_complete_executions(self):
        import freelist_cases as cases
        for trace in ([], [None], [{}], [{"free": []}, {"free": []}]):
            with self.assertRaises(ValueError):
                cases.validate_trace(["array"], trace)
        cases.validate_trace(["array"], [{"free": []}])

    def test_cli_capture_requires_each_target_on_both_engines(self):
        rows = json.loads((ROOT / 'verify/evidence/conversion-ledger.json').read_text())['rows']
        inspect = next(r for r in rows if r['reference']['entry'] == 'TestInspect')
        page = next(r for r in rows if r['reference']['entry'] == 'TestPage_dump')
        ledger = {'rows': [inspect, page]}
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)

            def coverage():
                pairs = builder['cli_pairs'](ledger, directory)
                self.assertNotIn(page['id'], pairs)
                return builder['observation_coverage'](ledger, pairs)

            for name in ('inspect_command_run', 'inspect_command_escapes_names_like_go_json',
                         'page_command_run'):
                for engine in ('go', 'rust'):
                    (directory / f'{name}.{engine}.jsonl').write_text('{"exit":0,"stdout":"61"}\n')
            self.assertEqual(coverage()['matched'], [inspect['id']])
            target = directory / 'inspect_command_run.go.jsonl'
            target.write_text('{"exit":0,"stdout":"62"}\n')
            self.assertEqual(coverage()['different'], [inspect['id']])
            target.unlink()
            self.assertIn(inspect['id'], coverage()['missing'])

    def test_successful_callbacks_have_semantic_comparators(self):
        ledger = runpy.run_path(str(ROOT / 'scripts/build-conversion-ledger.py'))
        rows = {r['reference']['entry']: r for r in ledger['read_matrix_rows']()}
        for name in ('TestTx_Check_ReadOnly', 'TestTx_ForEach_NoError'):
            self.assertEqual(rows[name]['comparator']['mode'], 'semantic-event', name)
        for name in ('TestTx_ForEach_WithError', 'TestBucket_Delete_ReadOnly'):
            self.assertEqual(rows[name]['comparator']['mode'], 'error-kind', name)

    def test_changed_comparator_cannot_inherit_pass(self):
        generator = runpy.run_path(str(ROOT / 'scripts/build-conversion-ledger.py'))
        row = generator['read_matrix_rows']()[0]
        old = dict(row, comparator={'mode': 'file-bytes'}, verification={'latest': 'pass'})
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / 'ledger.json'
            output.write_text(json.dumps({'rows': [old]}))
            generator['preserve_verification_status']([row], output)
        self.assertEqual(row['verification']['latest'], 'pending')
        self.assertNotIn('evidence', row['verification'])

    def test_requires_bound_outputs(self):
        row = json.loads((ROOT / 'verify/evidence/conversion-ledger.json').read_text())['rows'][0]
        ok = {'status': 'PASS'}
        results = {t.split(':')[-1]: True for t in row['rust_targets']}
        args = row, results, ok, ok, 'test'
        missing = build(*args)
        self.assertEqual(missing['status'], 'FAIL')
        digest = missing['actual']['dataset_sha256']
        event = {'sequence': 0, 'op': 'stats', 'status': 'OK', 'observable': {'count': 1}}
        pair = {engine: dict(id=row['id'], dataset_sha256=digest, mode=row['comparator']['mode'],
                             output=[event]) for engine in ('go', 'rust')}
        self.assertTrue(build(*args, pair)['comparator']['match'])
        malformed = {k: dict(v, output=[{'passed': True}]) for k,v in pair.items()}
        self.assertFalse(build(*args, malformed)['comparator']['match'])
        for key, value in [('output', [dict(event, observable={'count': True})]), ('mode', 'file-bytes'),
                           ('id', 'other'), ('dataset_sha256', 'other'), ('output', None)]:
            wrong = dict(pair, rust={**pair['rust'], key: value})
            self.assertFalse(build(*args, wrong)['comparator']['match'])


if __name__ == '__main__':
    unittest.main()
