package common

import (
	"encoding/json"
	"os"
	"strings"
	"testing"
)

func TestCommonObservations(t *testing.T) {
	check := func(err error) {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
	}
	var labels []string
	for _, bits := range []uint16{BranchPageFlag, LeafPageFlag, MetaPageFlag, FreelistPageFlag, 20000} {
		labels = append(labels, (&Page{flags: bits}).Typ())
	}
	var cases [][2]Pgids
	data, err := os.ReadFile(os.Getenv("BOLTDB_COMMON_INPUT"))
	check(err)
	check(json.Unmarshal(data, &cases))
	var results []Pgids
	for _, pair := range cases {
		results = append(results, append(Pgids{}, pair[0].Merge(pair[1])...))
	}
	f, err := os.CreateTemp(t.TempDir(), "dump")
	check(err)
	func() {
		old := os.Stderr
		defer func() { os.Stderr = old }()
		os.Stderr = f
		(&Page{id: 256}).hexdump(16)
	}()
	check(f.Close())
	raw, err := os.ReadFile(f.Name())
	check(err)
	out, err := json.Marshal(map[string]any{
		"TestPage_typ": labels, "TestPage_dump": []string{strings.TrimSpace(string(raw))},
		"TestPgids_merge": results[:2], "TestPgids_merge_quick": results[2:],
	})
	check(err)
	check(os.WriteFile(os.Getenv("BOLTDB_COMMON_OUTPUT"), out, 0600))
}
