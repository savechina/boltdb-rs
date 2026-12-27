package main

import (
	"fmt"
	bolt "go.etcd.io/bbolt"
	be "go.etcd.io/bbolt/errors"
	"strings"
)

func lifecycle(path, name string, size int) {
	db, err := bolt.Open(path, 0600, &bolt.Options{PageSize: size})
	must(err)
	defer func() { must(db.Close()) }()
	err = exerciseHandle(db, name)
	switch err {
	case be.ErrTxClosed:
		fmt.Print("TxClosed")
	case be.ErrTxNotWritable:
		fmt.Print("TxNotWritable")
	case be.ErrDatabaseNotOpen:
		fmt.Print("DatabaseNotOpen")
	default:
		panic(fmt.Sprintf("%s: unexpected result %v", name, err))
	}
}

func exerciseHandle(db *bolt.DB, name string) error {
	foo := []byte("foo")
	switch name {
	case "TestDB_Begin_ErrDatabaseNotOpen", "TestDB_BeginRW_Closed", "TestDB_Update_Closed":
		must(db.Close())
		if name == "TestDB_Update_Closed" {
			return db.Update(func(*bolt.Tx) error { return nil })
		}
		_, err := db.Begin(name == "TestDB_BeginRW_Closed")
		return err
	case "TestTx_Commit_ErrTxClosed", "TestTx_Rollback_ErrTxClosed", "TestTx_CreateBucket_ErrTxClosed", "TestTx_DeleteBucket_ErrTxClosed":
		tx, err := db.Begin(true)
		must(err)
		if name == "TestTx_Rollback_ErrTxClosed" {
			must(tx.Rollback())
			return tx.Rollback()
		}
		if name == "TestTx_Commit_ErrTxClosed" {
			_, err = tx.CreateBucket(foo)
			must(err)
		}
		must(tx.Commit())
		switch name {
		case "TestTx_CreateBucket_ErrTxClosed":
			_, err = tx.CreateBucket(foo)
			return err
		case "TestTx_DeleteBucket_ErrTxClosed":
			return tx.DeleteBucket(foo)
		default:
			return tx.Commit()
		}
	case "TestTx_Commit_ErrTxNotWritable", "TestTx_CreateBucket_ErrTxNotWritable", "TestTx_DeleteBucket_ReadOnly":
		tx, err := db.Begin(false)
		must(err)
		defer func() { must(tx.Rollback()) }()
		switch name {
		case "TestTx_CreateBucket_ErrTxNotWritable":
			_, err = tx.CreateBucket(foo)
			return err
		case "TestTx_DeleteBucket_ReadOnly":
			return tx.DeleteBucket(foo)
		default:
			return tx.Commit()
		}
	}
	tx, err := db.Begin(true)
	must(err)
	b, err := tx.CreateBucket([]byte("widgets"))
	must(err)
	if strings.HasSuffix(name, "_Closed") {
		must(tx.Rollback())
	} else {
		must(tx.Commit())
		tx, err = db.Begin(false)
		must(err)
		defer func() { must(tx.Rollback()) }()
		b = tx.Bucket([]byte("widgets"))
	}
	switch name {
	case "TestBucket_Put_Closed", "TestBucket_Put_ReadOnly":
		return b.Put(foo, []byte("bar"))
	case "TestBucket_Delete_Closed", "TestBucket_Delete_ReadOnly":
		return b.Delete(foo)
	case "TestBucket_NextSequence_Closed", "TestBucket_NextSequence_ReadOnly":
		_, err = b.NextSequence()
		return err
	case "TestBucket_ForEach_Closed":
		return b.ForEach(func(k, v []byte) error { return nil })
	default:
		panic(name)
	}
}
