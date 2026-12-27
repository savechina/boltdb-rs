# Source from run-gamma.sh. Pin the reported operators to their source sites.
# Review both the count and mutation-review.md when a site moves.
focus() {
  if [[ $module == all || $module == "$1" ]]; then
    args+=(--file "src/$1.rs" --re "^src/$1.rs:($2)")
  fi
}
focus cursor '123:.*try.propagate_to_unwrap|127:.*(relational.ge_to_gt|cond.always_false)|128:.*result.err_to_ok|130:.*(option.some_to_none|stmt.delete_assign)'
focus db '602:.*logical.or_remove_right|603:.*relational.lt_to_le|604:.*relational.gt_to_ge|606:.*result.err_to_ok|608:.*relational.gt_to_ge'
focus tx '1322:.*(cond.always_true|relational.gt_to_ge|literal.int_increment)|13(30|34|35|49|50|52|61|62|65|66):.*try.propagate_to_unwrap|1354:.*struct_field.omit|135[67]:.*literal.int_decrement|1370:.*cond.always_true|1372:.*assign.add_to_mul'
focus logger '333:.*(cond.always_true|relational.ge_to_gt|literal.int_decrement|literal.int_increment|literal.int_to_one|literal.int_to_zero|arith.sub_to_div|arith.sub_to_add)|336:.*(arith.add_to_sub|arith.sub_to_add|literal.int_increment|literal.int_decrement)'
