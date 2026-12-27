package bbolt

import (
	"bytes"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"syscall"
	"testing"
)

// Run in the pinned package via -overlay. No kernel I/O faults are assumed.
func TestPowerObservations(t *testing.T) {
	check := func(err error) {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
	}
	open := func(path string) *DB {
		db, err := Open(path, 0600, &Options{PageSize: 4096})
		check(err)
		return db
	}
	write := func(db *DB, generation byte) error {
		return db.Update(func(tx *Tx) error {
			b, err := tx.CreateBucketIfNotExists([]byte("data"))
			if err != nil {
				return err
			}
			for slot := byte(0); slot < 5; slot++ {
				if err := b.Put([]byte{generation, slot}, bytes.Repeat([]byte{generation}, 512)); err != nil {
					return err
				}
			}
			return nil
		})
	}
	commit := func(path string, generation byte) { db := open(path); check(write(db, generation)); check(db.Close()) }
	inventory := func(path string, generations int) int {
		db := open(path)
		count := 0
		check(db.View(func(tx *Tx) error {
			for err := range tx.Check() {
				check(err)
			}
			return tx.Bucket([]byte("data")).ForEach(func(k, v []byte) error {
				g := byte(count / 5)
				if !bytes.Equal(k, []byte{g, byte(count % 5)}) || !bytes.Equal(v, bytes.Repeat([]byte{g}, 512)) {
					t.Fatalf("invalid record %x", k)
				}
				count++
				return nil
			})
		}))
		check(db.Close())
		if count != generations*5 {
			t.Fatalf("partial generation: %d records", count)
		}
		return count
	}
	schedule := func(drop bool, rounds int) [][3]int {
		path := filepath.Join(t.TempDir(), "db")
		commit(path, 0)
		var trace [][3]int
		for gen := 1; gen <= rounds; gen++ {
			after := 0
			if drop {
				after = (gen - 1) % 3
			}
			db := open(path)
			original := db.ops.writeAt
			writes := 0
			db.ops.writeAt = func(b []byte, off int64) (int, error) {
				writes++
				if writes <= after {
					return original(b, off)
				}
				if drop {
					return len(b), nil
				}
				return 0, syscall.ENOSPC
			}
			err := write(db, byte(gen))
			if writes <= after {
				t.Fatal("no fault injected")
			}
			if drop {
				check(err)
			} else if !errors.Is(err, syscall.ENOSPC) {
				t.Fatalf("expected ENOSPC, got %v", err)
			}
			check(db.Close())
			recovered := inventory(path, gen)
			commit(path, byte(gen))
			trace = append(trace, [3]int{after, recovered, inventory(path, gen+1)})
		}
		return trace
	}
	path := filepath.Join(t.TempDir(), "basic")
	commit(path, 0)
	data, err := json.Marshal(map[string]any{
		"TestBasic":                       inventory(path, 1),
		"TestDropWritesExt4":              schedule(true, 1),
		"TestErrorWritesExt4":             schedule(false, 1),
		"TestRestartFromPowerFailureExt4": schedule(true, 6),
		"TestRestartFromPowerFailureXFS":  schedule(false, 6),
	})
	check(err)
	check(os.WriteFile(os.Getenv("BOLTDB_POWER_OUTPUT"), data, 0600))
}
