// Replay manydbs_test.go and movebucket_test.go with common seeded inputs.
package bbolt

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	berrors "go.etcd.io/bbolt/errors"
)

type namespacePlan struct {
	Keys    [][]string
	Cases   [][4]string
	Records map[string][][2]string
}

func nsOK(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func nsOpen(t *testing.T, path string) *DB {
	t.Helper()
	db, err := Open(path, 0600, &Options{PageSize: 4096})
	nsOK(t, err)
	t.Cleanup(func() { nsOK(t, db.Close()) })
	return db
}

func nsMany(t *testing.T, keys [][]string) [][]string {
	observed := make([][]string, len(keys))
	t.Run("many", func(t *testing.T) {
		for index, group := range keys {
			t.Run(strconv.Itoa(index), func(t *testing.T) {
				t.Parallel()
				path := filepath.Join(t.TempDir(), "db")
				db := nsOpen(t, path)
				for _, key := range group {
					nsOK(t, db.Update(func(tx *Tx) error {
						b, err := tx.CreateBucketIfNotExists([]byte("bucket"))
						if err != nil {
							return err
						}
						return b.Put([]byte(key), nil)
					}))
				}
				nsOK(t, db.Close())
				db = nsOpen(t, path)
				nsOK(t, db.View(func(tx *Tx) error {
					return tx.Bucket([]byte("bucket")).ForEach(func(k, v []byte) error {
						if v == nil || len(v) != 0 {
							t.Fatal("expected empty record")
						}
						observed[index] = append(observed[index], string(k))
						return nil
					})
				}))
			})
		}
	})
	return observed
}

const movingName = "bucketToMove"

func nsChild(tx *Tx, parent *Bucket, name string) *Bucket {
	if parent == nil {
		return tx.Bucket([]byte(name))
	}
	return parent.Bucket([]byte(name))
}
func nsCreate(t *testing.T, tx *Tx, parent *Bucket, name string, rows [][2]string) *Bucket {
	var b *Bucket
	var err error
	if parent == nil {
		b, err = tx.CreateBucket([]byte(name))
	} else {
		b, err = parent.CreateBucket([]byte(name))
	}
	nsOK(t, err)
	for _, r := range rows {
		nsOK(t, b.Put([]byte(r[0]), []byte(r[1])))
	}
	return b
}
func nsPath(t *testing.T, tx *Tx, path string, seed [][2]string) *Bucket {
	var parent *Bucket
	if path == "" {
		return nil
	}
	for _, name := range strings.Split(path, "/") {
		child := nsChild(tx, parent, name)
		if child == nil {
			if seed == nil {
				t.Fatal("missing parent", name)
			}
			child = nsCreate(t, tx, parent, name, seed)
		}
		parent = child
	}
	return parent
}

func nsSnapshot(t *testing.T, tx *Tx, path string) any {
	parent := nsPath(t, tx, path, nil)
	b := nsChild(tx, parent, movingName)
	if b == nil {
		if parent != nil {
			if v := parent.Get([]byte(movingName)); v != nil {
				return string(v)
			}
		}
		return nil
	}
	rows := make([][2]string, 0)
	nsOK(t, b.ForEach(func(k, v []byte) error {
		if v == nil {
			t.Fatal("unexpected nested bucket")
		}
		rows = append(rows, [2]string{string(k), string(v)})
		return nil
	}))
	return rows
}

func nsOutcome(t *testing.T, err error) string {
	switch err {
	case nil:
		return "OK"
	case berrors.ErrBucketNotFound:
		return "BucketNotFound"
	case berrors.ErrBucketExists:
		return "BucketExists"
	case berrors.ErrSameBuckets:
		return "SameBuckets"
	case berrors.ErrDifferentDB:
		return "DifferentDB"
	case berrors.ErrTxNotWritable:
		return "TxNotWritable"
	case berrors.ErrIncompatibleValue:
		return "IncompatibleValue"
	}
	t.Fatal(err)
	return ""
}

func nsMove(t *testing.T, c [4]string, records map[string][][2]string) []any {
	path := filepath.Join(t.TempDir(), "db")
	db := nsOpen(t, path)
	nsOK(t, db.Update(func(tx *Tx) error {
		for i, name := range c[:2] {
			parent := nsPath(t, tx, name, records["parent"])
			switch kind := c[i+2]; kind {
			case "":
			case "record":
				nsOK(t, parent.Put([]byte(movingName), []byte("bar")))
			default:
				nsCreate(t, tx, parent, movingName, records[kind])
			}
		}
		return nil
	}))
	snapshot := func(tx *Tx) []any { return []any{nsSnapshot(t, tx, c[0]), nsSnapshot(t, tx, c[1])} }
	var result []any
	nsOK(t, db.Update(func(tx *Tx) error {
		before := snapshot(tx)
		err := tx.MoveBucket([]byte(movingName), nsPath(t, tx, c[0], nil), nsPath(t, tx, c[1], nil))
		result = []any{before, nsOutcome(t, err), snapshot(tx)}
		return nil
	}))
	nsOK(t, db.Close())
	db = nsOpen(t, path)
	nsOK(t, db.View(func(tx *Tx) error { result = append(result, snapshot(tx)); return nil }))
	return result
}

func nsForeign(t *testing.T, different, srcWrite bool, rows [][2]string) string {
	dir := t.TempDir()
	left := nsOpen(t, filepath.Join(dir, "left"))
	right := left
	if different {
		right = nsOpen(t, filepath.Join(dir, "right"))
	}
	nsOK(t, left.Update(func(tx *Tx) error { nsPath(t, tx, "sb1/sb2", rows); return nil }))
	nsOK(t, right.Update(func(tx *Tx) error { nsPath(t, tx, "db1/db2", rows); return nil }))
	a, err := left.Begin(srcWrite)
	nsOK(t, err)
	defer a.Rollback()
	b, err := right.Begin(different || !srcWrite)
	nsOK(t, err)
	defer b.Rollback()
	src := nsPath(t, a, "sb1/sb2", nil)
	dst := nsPath(t, b, "db1/db2", nil)
	return nsOutcome(t, src.MoveBucket([]byte(movingName), dst))
}

func TestBoltNamespaceObservations(t *testing.T) {
	data, err := os.ReadFile(os.Getenv("BOLTDB_NAMESPACE_INPUT"))
	nsOK(t, err)
	var plan namespacePlan
	nsOK(t, json.Unmarshal(data, &plan))
	var moves [][]any
	for _, c := range plan.Cases {
		moves = append(moves, nsMove(t, c, plan.Records))
	}
	rows := plan.Records["parent"]
	out, err := json.Marshal(map[string]any{
		"TestTx_MoveBucket":            moves,
		"TestBucket_MoveBucket_DiffDB": nsForeign(t, true, true, rows),
		"TestBucket_MoveBucket_DiffTx": []string{nsForeign(t, false, true, rows), nsForeign(t, false, false, rows)},
		"TestManyDBs":                  nsMany(t, plan.Keys),
	})
	nsOK(t, err)
	nsOK(t, os.WriteFile(os.Getenv("BOLTDB_NAMESPACE_OUTPUT"), out, 0600))
}
