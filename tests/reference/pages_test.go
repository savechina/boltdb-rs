// A bbolt fixture is copied before each engine checks or repairs it.
package bbolt_test

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"testing"

	bolt "go.etcd.io/bbolt"
	"go.etcd.io/bbolt/internal/guts_cli"
	"go.etcd.io/bbolt/internal/surgeon"
)

func pageOK(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func pageDB(t *testing.T, path string) *bolt.DB {
	db, err := bolt.Open(path, 0600, &bolt.Options{PageSize: 4096})
	pageOK(t, err)
	t.Cleanup(func() { pageOK(t, db.Close()) })
	return db
}

func filledDB(t *testing.T, n int) string {
	path := filepath.Join(t.TempDir(), "input.db")
	db := pageDB(t, path)
	pageOK(t, db.Update(func(tx *bolt.Tx) error {
		b, err := tx.CreateBucket([]byte("data"))
		if err != nil {
			return err
		}
		for i := 0; i < n; i++ {
			if err = b.Put([]byte(fmt.Sprintf("%04d", i)), make([]byte, 100)); err != nil {
				return err
			}
		}
		return nil
	}))
	pageOK(t, db.Close())
	return path
}

func saveInput(t *testing.T, path, name string) {
	data, err := os.ReadFile(path)
	pageOK(t, err)
	pageOK(t, os.WriteFile(filepath.Join(os.Getenv("BOLTDB_PAGES_DIR"), name), data, 0600))
}

func pageMessages(tx *bolt.Tx, ids ...uint64) []string {
	messages := []string{}
	ch := func() <-chan error {
		if len(ids) == 0 {
			return tx.Check()
		}
		return tx.Check(bolt.WithPageId(ids[0]))
	}()
	for err := range ch {
		messages = append(messages, err.Error())
	}
	return messages
}

func revertTrace(t *testing.T) any {
	path := filledDB(t, 500)
	db := pageDB(t, path)
	pageOK(t, db.Update(func(tx *bolt.Tx) error {
		b := tx.Bucket([]byte("data"))
		if err := b.Put([]byte("0123"), []byte("new Value for 123")); err != nil {
			return err
		}
		if err := b.Put([]byte("1234b"), []byte("additional object")); err != nil {
			return err
		}
		return b.Delete([]byte("0246"))
	}))
	pageOK(t, db.Close())
	saveInput(t, path, "revert")
	snapshot := func() []any {
		db := pageDB(t, path)
		var out []any
		pageOK(t, db.View(func(tx *bolt.Tx) error {
			b := tx.Bucket([]byte("data"))
			for _, k := range []string{"0123", "1234b", "0246"} {
				v := b.Get([]byte(k))
				if v == nil {
					out = append(out, nil)
				} else {
					out = append(out, string(v))
				}
			}
			if errs := pageMessages(tx); len(errs) != 0 {
				t.Fatal(errs)
			}
			return nil
		}))
		pageOK(t, db.Close())
		return out
	}
	before := snapshot()
	pageOK(t, surgeon.RevertMetaPage(path))
	return []any{before, snapshot()}
}

func searchTrace(t *testing.T, key string) any {
	path := filledDB(t, 500)
	if key == "0451A" {
		db := pageDB(t, path)
		pageOK(t, db.Update(func(tx *bolt.Tx) error {
			b, err := tx.Bucket([]byte("data")).CreateBucket([]byte(key))
			if err != nil {
				return err
			}
			return b.Put([]byte("foo"), []byte("bar"))
		}))
		pageOK(t, db.Close())
	}
	saveInput(t, path, key)
	paths, err := surgeon.NewXRay(path).FindPathsToKey([]byte(key))
	pageOK(t, err)
	leaf := paths[0][len(paths[0])-1]
	p, _, err := guts_cli.ReadPage(path, uint64(leaf))
	pageOK(t, err)
	return []any{paths, string(p.LeafPageElement(0).Key()), string(p.LeafPageElement(p.Count() - 1).Key())}
}

func recursiveTrace(t *testing.T, kind string) []string {
	path := filledDB(t, 10000)
	x := surgeon.NewXRay(path)
	paths, err := x.FindPathsToKey([]byte("0451"))
	pageOK(t, err)
	if len(paths) != 1 {
		t.Fatal(paths)
	}
	src := paths[0][len(paths[0])-1]
	if kind == "misplaced" {
		paths, err = x.FindPathsToKey([]byte("7563"))
		pageOK(t, err)
		if len(paths) != 1 {
			t.Fatal(paths)
		}
		pageOK(t, surgeon.CopyPage(path, src, paths[0][len(paths[0])-1]))
	} else {
		p, data, err := guts_cli.ReadPage(path, uint64(src))
		pageOK(t, err)
		p.LeafPageElement(p.Count() / 2).Key()[0] = 'z'
		pageOK(t, guts_cli.WritePage(path, data))
	}
	saveInput(t, path, kind)
	db := pageDB(t, path)
	var result []string
	pageOK(t, db.Update(func(tx *bolt.Tx) error { result = pageMessages(tx); return nil }))
	return result
}

func scopedTrace(t *testing.T) any {
	path := filledDB(t, 100)
	db := pageDB(t, path)
	var root uint64
	pageOK(t, db.View(func(tx *bolt.Tx) error { root = uint64(tx.Bucket([]byte("data")).RootPage()); return nil }))
	pageOK(t, db.Close())
	branch, _, err := guts_cli.ReadPage(path, root)
	pageOK(t, err)
	var ids []uint64
	for _, child := range branch.BranchPageElements() {
		ids = append(ids, uint64(child.Pgid()))
	}
	victim := ids[len(ids)/2]
	p, data, err := guts_cli.ReadPage(path, victim)
	pageOK(t, err)
	p.LeafPageElement(1).Key()[0] = 0
	pageOK(t, guts_cli.WritePage(path, data))
	saveInput(t, path, "scoped")
	db = pageDB(t, path)
	var out []any
	pageOK(t, db.View(func(tx *bolt.Tx) error {
		for _, id := range ids {
			out = append(out, []any{id, pageMessages(tx, id)})
		}
		return nil
	}))
	return out
}

func nestedTrace(t *testing.T) any {
	path := filepath.Join(t.TempDir(), "nested")
	db := pageDB(t, path)
	pageOK(t, db.Update(func(tx *bolt.Tx) error {
		parent, err := tx.CreateBucket([]byte("parentBucket"))
		if err != nil {
			return err
		}
		fill := func(b *bolt.Bucket, n int) error {
			for i := 0; i < n; i++ {
				if err := b.Put([]byte(fmt.Sprintf("%04d", i)), []byte(fmt.Sprintf("value_%4d", i))); err != nil {
					return err
				}
			}
			return nil
		}
		if err = fill(parent, 10); err != nil {
			return err
		}
		child, err := parent.CreateBucket([]byte("nestedBucket"))
		if err != nil {
			return err
		}
		return fill(child, 2000)
	}))
	pageOK(t, db.Close())
	saveInput(t, path, "nested")
	db = pageDB(t, path)
	var out []any
	pageOK(t, db.View(func(tx *bolt.Tx) error {
		root := uint64(tx.Bucket([]byte("parentBucket")).RootPage())
		out = []any{root, pageMessages(tx, root)}
		return nil
	}))
	return out
}

func TestBoltPageObservations(t *testing.T) {
	out, err := json.Marshal(map[string]any{
		"TestRevertMetaPage":                         revertTrace(t),
		"TestFindPathsToKey":                         searchTrace(t, "0451"),
		"TestFindPathsToKey_Bucket":                  searchTrace(t, "0451A"),
		"TestTx_RecursivelyCheckPages_MisplacedPage": recursiveTrace(t, "misplaced"),
		"TestTx_RecursivelyCheckPages_CorruptedLeaf": recursiveTrace(t, "corrupted"),
		"TestTx_Check_CorruptPage":                   scopedTrace(t),
		"TestTx_Check_WithNestBucket":                nestedTrace(t),
	})
	pageOK(t, err)
	pageOK(t, os.WriteFile(os.Getenv("BOLTDB_PAGES_OUTPUT"), out, 0600))
}
