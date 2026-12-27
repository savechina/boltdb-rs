// Loaded by go test -overlay into the pinned bbolt internal/freelist package.
package freelist

import (
	"encoding/binary"
	"encoding/json"
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"
	"testing"

	"go.etcd.io/bbolt/internal/common"
)

type observation map[string]any

func reject(want string, run func()) (result observation) {
	defer func() {
		if got := fmt.Sprint(recover()); got != want {
			panic(fmt.Sprintf("want %q, got %q", want, got))
		}
		result = observation{"rejected": true}
	}()
	run()
	panic("unexpected success")
}

func encodeList(f Interface) []byte {
	size := f.EstimatedWritePageSize()
	buf := make([]byte, ((size+4095)/4096)*4096)
	p := common.LoadPage(buf)
	p.SetId(7)
	p.SetOverflow(uint32(len(buf)/4096 - 1))
	f.Write(p)
	return buf
}

func dumpIDs(path string, f Interface, prefix []byte) observation {
	ids := f.freePageIds()
	data := make([]byte, len(prefix)+8+8*len(ids))
	copy(data, prefix)
	binary.LittleEndian.PutUint64(data[len(prefix):], uint64(len(ids)))
	for i, id := range ids {
		binary.LittleEndian.PutUint64(data[len(prefix)+8+8*i:], uint64(id))
	}
	if err := os.WriteFile(path, data, 0600); err != nil {
		panic(err)
	}
	return observation{"length": len(data), "count": len(ids), "pending": f.PendingCount()}
}

func bulkRelease(n int) Interface {
	f := NewArrayFreelist()
	ids := make(common.Pgids, n+n/400)
	for i := range ids {
		ids[i] = common.Pgid((uint64(i) * 6364136223846793005 & ((1 << 63) - 1)) + 2)
	}
	sort.Sort(ids[:n])
	sort.Sort(ids[n:])
	f.pendingPageIds()[1] = &txPending{ids: ids[n:]}
	f.Init(ids[:n:n])
	f.release(1)
	return f
}

type replay struct {
	f     Interface
	saved [2][]byte
}

func (r *replay) step(command, path string) observation {
	fields := strings.Fields(command)
	op := fields[0]
	a := make([]uint64, len(fields)-1)
	for i, s := range fields[1:] {
		v, err := strconv.ParseUint(s, 10, 64)
		if err != nil {
			panic(err)
		}
		a[i] = v
	}
	out := observation{}
	f := r.f
	switch op {
	case "array":
		f = NewArrayFreelist()
	case "hash":
		f = NewHashMapFreelist()
	case "init":
		ids := make(common.Pgids, len(a))
		for i, v := range a {
			ids[i] = common.Pgid(v)
		}
		f.Init(ids)
	case "alloc", "allocCount":
		id := f.Allocate(common.Txid(a[0]), int(a[1]))
		if op == "allocCount" {
			return observation{"allocated": id != 0, "count": f.FreeCount()}
		}
		out["allocated"] = id
	case "drain":
		ids := common.Pgids{}
		for i := uint64(0); i < a[1]; i++ {
			id := f.Allocate(common.Txid(a[0]), 1)
			if id == 0 || f.Freed(id) {
				panic("unexpected allocation")
			}
			ids = append(ids, id)
		}
		sort.Sort(ids)
		out["allocated"] = ids
	case "free", "freeList":
		flag := uint16(common.LeafPageFlag)
		if op == "freeList" {
			flag = common.FreelistPageFlag
		}
		f.Free(common.Txid(a[0]), common.NewPage(common.Pgid(a[1]), flag, 0, uint32(a[2])))
	case "rollback":
		f.Rollback(common.Txid(a[0]))
	case "release":
		f.release(common.Txid(a[0]))
	case "reader":
		f.AddReadonlyTXID(common.Txid(a[0]))
	case "releaseAll":
		f.ReleasePendingPages()
	case "range":
		f.releaseRange(common.Txid(a[0]), common.Txid(a[1]))
	case "sort":
		ids := make([]common.Txid, len(a))
		for i, id := range a {
			ids[i] = common.Txid(id)
		}
		sort.Sort(txIDx(ids))
		return observation{"sorted": ids}
	case "save":
		b := encodeList(f)
		r.saved[a[0]] = b
		size := f.EstimatedWritePageSize()
		out["data"] = fmt.Sprintf("%x", b[:size])
	case "read":
		f.Read(common.LoadPage(r.saved[a[0]]))
	case "reload":
		f.Reload(common.LoadPage(r.saved[a[0]]))
	case "raw":
		buf := make([]byte, 4096)
		buf[0], buf[8], buf[10], buf[16], buf[24] = 7, 16, 2, 23, 50
		f.Read(common.LoadPage(buf))
	case "branch":
		return reject("invalid freelist page: 0, page type is branch", func() { f.Read(common.NewPage(0, common.BranchPageFlag, 0, 0)) })
	case "invalidAlloc":
		return reject("invalid page allocation: 1", func() { f.Allocate(1, 1) })
	case "unsorted":
		return reject("pgids not sorted", func() { f.Init(common.Pgids{25, 5}) })
	case "meta":
		return reject(fmt.Sprintf("cannot free page 0 or 1: %d", a[0]), func() { f.Free(100, common.NewPage(common.Pgid(a[0]), common.LeafPageFlag, 0, 0)) })
	case "doubleFree":
		return reject("page 12 already freed", func() { f.Free(100, common.NewPage(12, common.LeafPageFlag, 0, 3)) })
	case "sameTx":
		stage := "rollback"
		common.Verify(func() { stage = "free" })
		return reject(stage+": freed page (5) was allocated by the same transaction (5)", func() {
			f.Free(5, common.NewPage(5, common.LeafPageFlag, 0, 0))
			f.Rollback(5)
		})
	case "merge":
		h := f.(*hashMap)
		h.mergeWithExistingSpan(common.Pgid(a[0]))
		out["forward"], out["backward"] = h.forwardMap, h.backwardMap
	case "spans":
		h := f.(*hashMap)
		for i := uint64(0); i < 100000; {
			n := 1 + (i*7919+37)%999
			h.forwardMap[common.Pgid(i)] = n
			if a[0] == 1 {
				h.freePagesCount += n
			}
			i += n
		}
		if a[0] == 0 {
			// Benchmark_freelist_hashmapGetFreePageIDs deliberately leaves
			// freePagesCount unset. Check the assertion before replaying its
			// default-mode enumeration, then restore verification immediately.
			reject(fmt.Sprintf("assertion failed: freePagesCount (0) is out of sync with free pages map (%d)", h.hashmapFreeCountSlow()), func() { h.freePageIds() })
			defer common.DisableVerifications()()
		}
		return dumpIDs(path, h, nil)
	case "bulk":
		return dumpIDs(path, bulkRelease(int(a[0])), nil)
	case "cross":
		writer := NewArrayFreelist()
		if a[1] == 1 {
			writer = NewHashMapFreelist()
		}
		for i := uint64(0); i < a[0]; i++ {
			writer.Free(1, common.NewPage(common.Pgid(i+2), common.LeafPageFlag, 0, 0))
		}
		writer.ReleasePendingPages()
		data := encodeList(writer)
		reader := NewHashMapFreelist()
		if a[1] == 1 {
			reader = NewArrayFreelist()
		}
		reader.Read(common.LoadPage(data))
		return dumpIDs(path, reader, data)
	default:
		panic(command)
	}
	r.f = f
	out["free"] = append(common.Pgids{}, f.freePageIds()...)
	out["count"] = f.Count()
	if op != "merge" {
		cached := common.Pgids{}
		for id := common.Pgid(0); id < 64; id++ {
			if f.Freed(id) {
				cached = append(cached, id)
			}
		}
		out["cached"] = cached
	}
	pending := map[common.Txid]any{}
	for tid, p := range f.pendingPageIds() {
		pending[tid] = []any{p.ids, p.alloctx}
	}
	out["pending"] = pending
	switch h := f.(type) {
	case *array:
		out["allocs"] = h.allocs
	case *hashMap:
		out["allocs"] = h.allocs
	}
	return out
}

func TestBoltObservations(t *testing.T) {
	data, err := os.ReadFile(os.Getenv("BOLTDB_FREELIST_INPUT"))
	if err != nil {
		t.Fatal(err)
	}
	plans := map[string][]string{}
	if err = json.Unmarshal(data, &plans); err != nil {
		t.Fatal(err)
	}
	output := os.Getenv("BOLTDB_FREELIST_OUTPUT")
	results := map[string][]json.RawMessage{}
	for key, commands := range plans {
		r := replay{}
		for i, command := range commands {
			event := r.step(command, fmt.Sprintf("%s.%s.%d", output, key, i))
			encoded, err := json.Marshal(event)
			if err != nil {
				t.Fatal(err)
			}
			results[key] = append(results[key], encoded)
		}
	}
	data, err = json.Marshal(results)
	if err != nil {
		t.Fatal(err)
	}
	if err = os.WriteFile(output, data, 0600); err != nil {
		t.Fatal(err)
	}
}
