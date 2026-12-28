package main

import (
	"encoding/json"
	"os"
	"strconv"
	"sync"

	bolt "go.etcd.io/bbolt"
)

// Each writer owns one slot. A read observes either the previous round
// or a concurrent write. The final ordered state is schedule independent.
func simulate(path string, args []string) {
	num := func(i int) int { n, err := strconv.Atoi(args[i]); must(err); return n }
	rounds, ops, workers := num(0), num(1), num(2)
	opts := &bolt.Options{NoSync: true, NoFreelistSync: args[3] == "true", PageSize: num(4)}
	name := []byte("simulation")
	var snapshots []map[string]string
	for round := 1; round <= rounds; round++ {
		db, err := bolt.Open(path, 0600, opts)
		must(err)
		must(db.Update(func(tx *bolt.Tx) error { _, err := tx.CreateBucketIfNotExists(name); return err }))
		var wg sync.WaitGroup
		for worker := 0; worker < workers; worker++ {
			wg.Add(1)
			go func() {
				defer wg.Done()
				for i := worker; i < ops; i += workers {
					key := []byte(strconv.Itoa(i / 10))
					operation := db.View
					if i%5 == 0 {
						operation = db.Update
					}
					must(operation(func(tx *bolt.Tx) error {
						b := tx.Bucket(name)
						if i%10 == 0 {
							return b.Put(key, []byte(strconv.Itoa(round)))
						}
						v := b.Get(key)
						if !(v == nil && round == 1) && string(v) != strconv.Itoa(round-1) && string(v) != strconv.Itoa(round) {
							panic("invalid snapshot")
						}
						return nil
					}))
				}
			}()
		}
		wg.Wait()
		must(db.Close())
		db, err = bolt.Open(path, 0600, opts)
		must(err)
		state := map[string]string{}
		must(db.View(func(tx *bolt.Tx) error {
			for err := range tx.Check() {
				must(err)
			}
			return tx.Bucket(name).ForEach(func(k, v []byte) error { state[string(k)] = string(v); return nil })
		}))
		snapshots = append(snapshots, state)
		must(db.Close())
	}
	must(json.NewEncoder(os.Stdout).Encode(snapshots))
}
