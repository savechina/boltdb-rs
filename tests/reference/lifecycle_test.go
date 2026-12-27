// Package overlay for the lifecycle cases in db_test and db_whitebox_test.
package bbolt

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"

	berrors "go.etcd.io/bbolt/errors"
)

func lifecycleOK(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}
func lifecycleOpen(t *testing.T, path string, opts *Options) *DB {
	t.Helper()
	db, err := Open(path, 0600, opts)
	lifecycleOK(t, err)
	return db
}

func concurrentOpenTrace(t *testing.T) []int {
	path := filepath.Join(t.TempDir(), "db")
	rounds := make([]int, 30)
	for i := range rounds {
		done := make(chan error, 30)
		for j := 0; j < 30; j++ {
			go func() {
				db, err := Open(path, 0600, nil)
				if err == nil {
					err = db.Close()
				}
				done <- err
			}()
		}
		for j := 0; j < 30; j++ {
			lifecycleOK(t, <-done)
			rounds[i]++
		}
	}
	return rounds
}

func pinnedTrace(t *testing.T) any {
	db := lifecycleOpen(t, filepath.Join(t.TempDir(), "db"), &Options{InitialMmapSize: 1 << 30})
	defer db.Close()
	r, err := db.Begin(false)
	lifecycleOK(t, err)
	defer r.Rollback()
	w, err := db.Begin(true)
	lifecycleOK(t, err)
	b, err := w.CreateBucket([]byte("test"))
	lifecycleOK(t, err)
	lifecycleOK(t, b.Put([]byte("foo"), make([]byte, 1<<27)))
	done := make(chan error, 1)
	go func() { done <- w.Commit() }()
	select {
	case err = <-done:
		lifecycleOK(t, err)
	case <-time.After(5 * time.Second):
		t.Fatal("reader blocked commit")
	}
	isolated := r.Bucket([]byte("test")) == nil
	lifecycleOK(t, r.Rollback())
	size := 0
	lifecycleOK(t, db.View(func(tx *Tx) error {
		size = len(tx.Bucket([]byte("test")).Get([]byte("foo")))
		return nil
	}))
	return map[string]any{"isolated": isolated, "size": size}
}

func pendingTrace(t *testing.T, write bool) any {
	db := lifecycleOpen(t, filepath.Join(t.TempDir(), "db"), nil)
	tx, err := db.Begin(write)
	lifecycleOK(t, err)
	started := make(chan struct{})
	done := make(chan error, 1)
	go func() { close(started); done <- db.Close() }()
	<-started
	time.Sleep(100 * time.Millisecond)
	early := len(done) > 0
	if write {
		err = tx.Commit()
	} else {
		err = tx.Rollback()
	}
	lifecycleOK(t, err)
	select {
	case err = <-done:
		lifecycleOK(t, err)
	case <-time.After(5 * time.Second):
		t.Fatal("close did not finish")
	}
	return map[string]any{"early": early, "closed": !db.opened}
}

func modeTrace(t *testing.T, query bool) []any {
	path := filepath.Join(t.TempDir(), "db")
	lifecycleOK(t, lifecycleOpen(t, path, nil).Close())
	var states []any
	for _, opts := range []*Options{{}, {ReadOnly: true, PreLoadFreelist: true}, {ReadOnly: true}} {
		db := lifecycleOpen(t, path, opts)
		if query {
			tx, err := db.Begin(!opts.ReadOnly)
			lifecycleOK(t, err)
			page, err := tx.Page(0)
			switch {
			case err == berrors.ErrFreePagesNotLoaded:
				states = append(states, "unloaded")
			case err == nil && page != nil:
				states = append(states, "ok")
			default:
				t.Fatalf("unexpected page result %v %v", page, err)
			}
			if opts.ReadOnly {
				err = tx.Rollback()
			} else {
				err = tx.Commit()
			}
			lifecycleOK(t, err)
		} else {
			states = append(states, db.freelist != nil)
		}
		lifecycleOK(t, db.Close())
	}
	return states
}

func TestBoltLifecycleObservations(t *testing.T) {
	db := lifecycleOpen(t, filepath.Join(t.TempDir(), "db"), nil)
	lifecycleOK(t, db.Close())
	data, err := json.Marshal(map[string]any{
		"TestOpen_MultipleGoroutines": concurrentOpenTrace(t),
		"TestDB_Open_InitialMmapSize": pinnedTrace(t),
		"TestDB_Close_PendingTx_RW":   pendingTrace(t, true),
		"TestDB_Close_PendingTx_RO":   pendingTrace(t, false),
		"TestDBUnmap":                 map[string]any{"released": db.dataref == nil && db.data == nil, "size": db.datasz},
		"TestOpenWithPreLoadFreelist": modeTrace(t, false),
		"TestMethodPage":              modeTrace(t, true),
	})
	lifecycleOK(t, err)
	lifecycleOK(t, os.WriteFile(os.Getenv("BOLTDB_LIFECYCLE_OUTPUT"), data, 0600))
}
