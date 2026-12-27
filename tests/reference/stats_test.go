// Loaded with go test -overlay so the private TxStats.add is exercised.
package bbolt

import (
	"encoding/json"
	"os"
	"testing"
	"time"
)

func observedCounters(s TxStats) []int64 {
	return []int64{s.GetPageCount(), s.GetPageAlloc(), s.GetCursorCount(), s.GetNodeCount(),
		s.GetNodeDeref(), s.GetRebalance(), int64(s.GetRebalanceTime()), s.GetSplit(), s.GetSpill(),
		int64(s.GetSpillTime()), s.GetWrite(), int64(s.GetWriteTime())}
}

func TestBoltStatisticsObservations(t *testing.T) {
	var input [2][12]int64
	if err := json.Unmarshal([]byte(os.Getenv("BOLTDB_STATS_INPUT")), &input); err != nil {
		t.Fatal(err)
	}
	makeStats := func(v [12]int64) TxStats {
		return TxStats{PageCount: v[0], PageAlloc: v[1], CursorCount: v[2], NodeCount: v[3],
			NodeDeref: v[4], Rebalance: v[5], RebalanceTime: time.Duration(v[6]), Split: v[7],
			Spill: v[8], SpillTime: time.Duration(v[9]), Write: v[10], WriteTime: time.Duration(v[11])}
	}
	a, b := makeStats(input[0]), makeStats(input[1])
	diff := b.Sub(&a)
	b.add(&a)
	var s TxStats
	s.IncPageCount(a.PageCount)
	s.IncPageAlloc(a.PageAlloc)
	s.IncCursorCount(a.CursorCount)
	s.IncNodeCount(a.NodeCount)
	s.IncNodeDeref(a.NodeDeref)
	s.IncRebalance(a.Rebalance)
	s.IncRebalanceTime(a.RebalanceTime)
	s.IncSplit(a.Split)
	s.IncSpill(a.Spill)
	s.IncSpillTime(a.SpillTime)
	s.IncWrite(a.Write)
	s.IncWriteTime(a.WriteTime)
	old := Stats{TxStats: TxStats{PageCount: 3}, FreePageN: 4}
	next := Stats{TxStats: TxStats{PageCount: 10}, FreePageN: 14}
	delta := next.Sub(&old)
	out, err := json.Marshal(map[string][]int64{
		"TestDBStats_Sub":                 {delta.TxStats.GetPageCount(), int64(delta.FreePageN)},
		"TestTxStats_add":                 observedCounters(b),
		"TestTxStats_GetAndIncAtomically": observedCounters(s),
		"TestTxStats_Sub":                 observedCounters(diff),
	})
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(os.Getenv("BOLTDB_STATS_OUTPUT"), out, 0600); err != nil {
		t.Fatal(err)
	}
}
