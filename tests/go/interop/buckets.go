package main

import (
	"fmt"
	bolt "go.etcd.io/bbolt"
	"io"
)

func bucketCase(db *bolt.DB, name string) any {
	root := []byte("widgets")
	check := func() {
		must(db.View(func(tx *bolt.Tx) error {
			for err := range tx.Check() {
				must(err)
			}
			return nil
		}))
	}
	switch name {
	case "TestBucket_Get_Capacity":
		must(db.Update(func(tx *bolt.Tx) error {
			b, e := tx.CreateBucket([]byte("bucket"))
			must(e)
			return b.Put([]byte("key"), []byte("val"))
		}))
		var result []string
		must(db.View(func(tx *bolt.Tx) error {
			b := tx.Bucket([]byte("bucket"))
			k, v := b.Cursor().First()
			if len(k) != cap(k) || len(v) != cap(v) {
				panic("excess capacity")
			}
			result = []string{string(append(k, "123"...)), string(append(v, "123"...)), string(b.Get([]byte("key")))}
			return nil
		}))
		return result
	case "TestBucket_ForEachBucket", "TestBucket_ForEachBucket_NoBuckets":
		var seen [][]string
		visit := func(b *bolt.Bucket) {
			items := []string{}
			must(b.ForEachBucket(func(k []byte) error { items = append(items, string(k)); return nil }))
			seen = append(seen, items)
		}
		must(db.Update(func(tx *bolt.Tx) error {
			b, e := tx.CreateBucket(root)
			must(e)
			must(b.Put([]byte("foo"), []byte("0000")))
			if name == "TestBucket_ForEachBucket" {
				_, e = b.CreateBucket([]byte("zsubbucket"))
				must(e)
			}
			must(b.Put([]byte("baz"), []byte("0001")))
			must(b.Put([]byte("bar"), []byte("0002")))
			if name == "TestBucket_ForEachBucket" {
				_, e = b.CreateBucket([]byte("csubbucket"))
				must(e)
			}
			visit(b)
			return nil
		}))
		must(db.View(func(tx *bolt.Tx) error { visit(tx.Bucket(root)); return nil }))
		return seen
	case "TestBucket_ForEach_ShortCircuit":
		var seen []string
		must(db.Update(func(tx *bolt.Tx) error {
			b, e := tx.CreateBucket(root)
			must(e)
			for _, k := range []string{"bar", "baz", "foo"} {
				must(b.Put([]byte(k), []byte("0000")))
			}
			e = b.ForEach(func(k, v []byte) error {
				seen = append(seen, string(k))
				if string(k) == "baz" {
					return io.ErrUnexpectedEOF
				}
				return nil
			})
			if e != io.ErrUnexpectedEOF || len(seen) != 2 {
				panic("wrong callback outcome")
			}
			return nil
		}))
		return seen
	case "TestBucket_Stats_Small", "TestBucket_Stats_EmptyBucket", "TestBucket_Stats_Nested":
		root = []byte("whozawhats")
		if name == "TestBucket_Stats_Nested" {
			root = []byte("foo")
		}
		must(db.Update(func(tx *bolt.Tx) error {
			b, e := tx.CreateBucket(root)
			must(e)
			if name == "TestBucket_Stats_Small" {
				return b.Put([]byte("foo"), []byte("bar"))
			}
			if name == "TestBucket_Stats_Nested" {
				for i := 0; i < 100; i++ {
					k := []byte(fmt.Sprintf("%02d", i))
					must(b.Put(k, k))
				}
				for _, child := range []string{"bar", "baz"} {
					b, e = b.CreateBucket([]byte(child))
					must(e)
					for i := 0; i < 10; i++ {
						k := []byte(fmt.Sprint(i))
						must(b.Put(k, k))
					}
				}
			}
			return nil
		}))
		check()
		var s bolt.BucketStats
		must(db.View(func(tx *bolt.Tx) error { s = tx.Bucket(root).Stats(); return nil }))
		return []int{s.BranchPageN, s.BranchOverflowN, s.LeafPageN, s.LeafOverflowN, s.KeyN, s.Depth, s.BranchAlloc, s.BranchInuse, s.LeafAlloc, s.LeafInuse, s.BucketN, s.InlineBucketN, s.InlineBucketInuse}
	case "TestBucket_Inspect":
		must(db.Update(func(tx *bolt.Tx) error {
			buckets := map[string]*bolt.Bucket{}
			for _, item := range []struct {
				parent, key string
				n           int
			}{{"", "b1", 3}, {"", "b2", 4}, {"b1", "b1_1", 6}, {"b1", "b1_2", 7}, {"b1", "b1_3", 8}, {"b2", "b2_1", 10}, {"b2", "b2_2", 12}, {"b2", "b2_3", 11}, {"b2_2", "b2_2_1", 2}, {"b2_2", "b2_2_2", 3}} {
				create := tx.CreateBucket
				if item.parent != "" {
					create = buckets[item.parent].CreateBucket
				}
				b, e := create([]byte(item.key))
				must(e)
				buckets[item.key] = b
				for i := 0; i < item.n; i++ {
					k := []byte(fmt.Sprintf("%02d", i))
					must(b.Put(k, k))
				}
			}
			return nil
		}))
		check()
		var tree bolt.BucketStructure
		must(db.View(func(tx *bolt.Tx) error { tree = tx.Inspect(); return nil }))
		return tree
	case "TestBucket_Nested":
		for stage := 0; stage < 4; stage++ {
			must(db.Update(func(tx *bolt.Tx) error {
				b := tx.Bucket(root)
				switch stage {
				case 0:
					b, e := tx.CreateBucket(root)
					must(e)
					_, e = b.CreateBucket([]byte("foo"))
					must(e)
					return b.Put([]byte("bar"), []byte("0000"))
				case 1:
					return b.Put([]byte("bar"), []byte("xxxx"))
				case 2:
					for i := 0; i < 10000; i++ {
						k := []byte(fmt.Sprint(i))
						must(b.Put(k, k))
					}
				case 3:
					return b.Bucket([]byte("foo")).Put([]byte("baz"), []byte("yyyy"))
				}
				return nil
			}))
			check()
		}
		var result []string
		must(db.View(func(tx *bolt.Tx) error {
			b := tx.Bucket(root)
			result = []string{string(b.Get([]byte("bar"))), string(b.Bucket([]byte("foo")).Get([]byte("baz")))}
			for i := 0; i < 10000; i++ {
				result = append(result, string(b.Get([]byte(fmt.Sprint(i)))))
			}
			return nil
		}))
		return result
	default:
		panic(name)
	}
}
