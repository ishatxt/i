/// Self-contained modern opaque-pointer (`ptr`) LLVM IR runtime helpers emitted on demand
/// for I v4.0.0 features: effect mocking, string utilities, pattern matching, and JSON.

pub const STRDUP_IR: &str = r#"
define internal ptr @__i_strdup(ptr %s) {
entry:
  %is_null = icmp eq ptr %s, null
  br i1 %is_null, label %ret_empty, label %copy

ret_empty:
  %ebuf = call ptr @malloc(i64 1)
  store i8 0, ptr %ebuf
  ret ptr %ebuf

copy:
  %len = call i64 @strlen(ptr %s)
  %sz = add i64 %len, 1
  %buf = call ptr @malloc(i64 %sz)
  %ignored = call ptr @memcpy(ptr %buf, ptr %s, i64 %sz)
  ret ptr %buf
}
"#;

pub const MOCK_FILES_IR: &str = r#"
@__i_mf_depth = internal global i64 0
@__i_mf_keys = internal global ptr null
@__i_mf_vals = internal global ptr null
@__i_mf_len = internal global i64 0
@__i_mf_cap = internal global i64 0

define internal void @__i_mf_clear() {
entry:
  %i = alloca i64
  store i64 0, ptr %i
  br label %cond

cond:
  %idx = load i64, ptr %i
  %len = load i64, ptr @__i_mf_len
  %more = icmp slt i64 %idx, %len
  br i1 %more, label %body, label %done

body:
  %keys = load ptr, ptr @__i_mf_keys
  %kp = getelementptr inbounds ptr, ptr %keys, i64 %idx
  %k = load ptr, ptr %kp
  call void @free(ptr %k)
  %vals = load ptr, ptr @__i_mf_vals
  %vp = getelementptr inbounds ptr, ptr %vals, i64 %idx
  %v = load ptr, ptr %vp
  call void @free(ptr %v)
  %next = add i64 %idx, 1
  store i64 %next, ptr %i
  br label %cond

done:
  store i64 0, ptr @__i_mf_len
  ret void
}

define internal void @__i_mock_files_enter() {
entry:
  %d = load i64, ptr @__i_mf_depth
  %is0 = icmp eq i64 %d, 0
  br i1 %is0, label %reset, label %inc

reset:
  call void @__i_mf_clear()
  br label %inc

inc:
  %nd = add i64 %d, 1
  store i64 %nd, ptr @__i_mf_depth
  ret void
}

define internal void @__i_mock_files_exit() {
entry:
  %d = load i64, ptr @__i_mf_depth
  %gt0 = icmp sgt i64 %d, 0
  br i1 %gt0, label %dec, label %done

dec:
  %nd = sub i64 %d, 1
  store i64 %nd, ptr @__i_mf_depth
  %is0 = icmp eq i64 %nd, 0
  br i1 %is0, label %reset, label %done

reset:
  call void @__i_mf_clear()
  br label %done

done:
  ret void
}

define internal i64 @__i_mf_find(ptr %path) {
entry:
  %i = alloca i64
  store i64 0, ptr %i
  br label %cond

cond:
  %idx = load i64, ptr %i
  %len = load i64, ptr @__i_mf_len
  %more = icmp slt i64 %idx, %len
  br i1 %more, label %body, label %not_found

body:
  %keys = load ptr, ptr @__i_mf_keys
  %kp = getelementptr inbounds ptr, ptr %keys, i64 %idx
  %k = load ptr, ptr %kp
  %cmp = call i32 @strcmp(ptr %k, ptr %path)
  %eq = icmp eq i32 %cmp, 0
  br i1 %eq, label %found, label %step

found:
  ret i64 %idx

step:
  %next = add i64 %idx, 1
  store i64 %next, ptr %i
  br label %cond

not_found:
  ret i64 -1
}

define internal i1 @__i_mock_file_write(ptr %path, ptr %text, i1 %append) {
entry:
  %idx = call i64 @__i_mf_find(ptr %path)
  %found = icmp sge i64 %idx, 0
  br i1 %found, label %update, label %insert

update:
  %vals_u = load ptr, ptr @__i_mf_vals
  %vp_u = getelementptr inbounds ptr, ptr %vals_u, i64 %idx
  %old = load ptr, ptr %vp_u
  br i1 %append, label %do_append, label %do_replace

do_append:
  %l1 = call i64 @strlen(ptr %old)
  %l2 = call i64 @strlen(ptr %text)
  %sum = add i64 %l1, %l2
  %tot = add i64 %sum, 1
  %nb = call ptr @malloc(i64 %tot)
  %ig1 = call ptr @memcpy(ptr %nb, ptr %old, i64 %l1)
  %dst2 = getelementptr inbounds i8, ptr %nb, i64 %l1
  %ig2 = call ptr @memcpy(ptr %dst2, ptr %text, i64 %l2)
  %endp = getelementptr inbounds i8, ptr %nb, i64 %sum
  store i8 0, ptr %endp
  call void @free(ptr %old)
  store ptr %nb, ptr %vp_u
  ret i1 true

do_replace:
  %dup_r = call ptr @__i_strdup(ptr %text)
  call void @free(ptr %old)
  store ptr %dup_r, ptr %vp_u
  ret i1 true

insert:
  %len = load i64, ptr @__i_mf_len
  %cap = load i64, ptr @__i_mf_cap
  %full = icmp sge i64 %len, %cap
  br i1 %full, label %grow, label %store

grow:
  %is_z = icmp eq i64 %cap, 0
  %c2 = mul i64 %cap, 2
  %new_cap = select i1 %is_z, i64 8, i64 %c2
  %bytes = mul i64 %new_cap, 8
  %ok_k = load ptr, ptr @__i_mf_keys
  %nk = call ptr @realloc(ptr %ok_k, i64 %bytes)
  store ptr %nk, ptr @__i_mf_keys
  %ok_v = load ptr, ptr @__i_mf_vals
  %nv = call ptr @realloc(ptr %ok_v, i64 %bytes)
  store ptr %nv, ptr @__i_mf_vals
  store i64 %new_cap, ptr @__i_mf_cap
  br label %store

store:
  %karr = load ptr, ptr @__i_mf_keys
  %varr = load ptr, ptr @__i_mf_vals
  %kd = call ptr @__i_strdup(ptr %path)
  %vd = call ptr @__i_strdup(ptr %text)
  %kslot = getelementptr inbounds ptr, ptr %karr, i64 %len
  %vslot = getelementptr inbounds ptr, ptr %varr, i64 %len
  store ptr %kd, ptr %kslot
  store ptr %vd, ptr %vslot
  %nlen = add i64 %len, 1
  store i64 %nlen, ptr @__i_mf_len
  ret i1 true
}

define internal i1 @__i_mock_file_exists(ptr %path) {
entry:
  %idx = call i64 @__i_mf_find(ptr %path)
  %ok = icmp sge i64 %idx, 0
  ret i1 %ok
}

define internal ptr @__i_mock_file_read(ptr %path) {
entry:
  %idx = call i64 @__i_mf_find(ptr %path)
  %ok = icmp sge i64 %idx, 0
  br i1 %ok, label %found, label %miss

found:
  %vals = load ptr, ptr @__i_mf_vals
  %vp = getelementptr inbounds ptr, ptr %vals, i64 %idx
  %v = load ptr, ptr %vp
  %dup = call ptr @__i_strdup(ptr %v)
  ret ptr %dup

miss:
  ret ptr null
}
"#;

pub const MOCK_IO_IR: &str = r#"
@__i_mio_depth = internal global i64 0
@__i_mio_buf = internal global ptr null
@__i_mio_len = internal global i64 0
@__i_mio_cap = internal global i64 0

define internal void @__i_mio_reset() {
entry:
  store i64 0, ptr @__i_mio_len
  %b = load ptr, ptr @__i_mio_buf
  %ok = icmp ne ptr %b, null
  br i1 %ok, label %zero, label %done

zero:
  store i8 0, ptr %b
  br label %done

done:
  ret void
}

define internal void @__i_mock_io_enter() {
entry:
  %d = load i64, ptr @__i_mio_depth
  %is0 = icmp eq i64 %d, 0
  br i1 %is0, label %reset, label %inc

reset:
  call void @__i_mio_reset()
  br label %inc

inc:
  %nd = add i64 %d, 1
  store i64 %nd, ptr @__i_mio_depth
  ret void
}

define internal void @__i_mock_io_exit() {
entry:
  %d = load i64, ptr @__i_mio_depth
  %gt0 = icmp sgt i64 %d, 0
  br i1 %gt0, label %dec, label %done

dec:
  %nd = sub i64 %d, 1
  store i64 %nd, ptr @__i_mio_depth
  %is0 = icmp eq i64 %nd, 0
  br i1 %is0, label %reset, label %done

reset:
  call void @__i_mio_reset()
  br label %done

done:
  ret void
}

define internal void @__i_mock_io_append(ptr %s) {
entry:
  %slen = call i64 @strlen(ptr %s)
  %cur = load i64, ptr @__i_mio_len
  %need_no_nul = add i64 %cur, %slen
  %need = add i64 %need_no_nul, 1
  %cap = load i64, ptr @__i_mio_cap
  %small = icmp sgt i64 %need, %cap
  br i1 %small, label %grow, label %write

grow:
  %is_z = icmp eq i64 %cap, 0
  %c2 = mul i64 %cap, 2
  %base = select i1 %is_z, i64 256, i64 %c2
  %big_enough = icmp sge i64 %base, %need
  %need_pad = add i64 %need, 256
  %new_cap = select i1 %big_enough, i64 %base, i64 %need_pad
  %old_b = load ptr, ptr @__i_mio_buf
  %new_b = call ptr @realloc(ptr %old_b, i64 %new_cap)
  store ptr %new_b, ptr @__i_mio_buf
  store i64 %new_cap, ptr @__i_mio_cap
  br label %write

write:
  %buf = load ptr, ptr @__i_mio_buf
  %dst = getelementptr inbounds i8, ptr %buf, i64 %cur
  %ig = call ptr @memcpy(ptr %dst, ptr %s, i64 %slen)
  %endp = getelementptr inbounds i8, ptr %buf, i64 %need_no_nul
  store i8 0, ptr %endp
  store i64 %need_no_nul, ptr @__i_mio_len
  ret void
}

define internal ptr @__i_mock_io_get() {
entry:
  %b = load ptr, ptr @__i_mio_buf
  %is_null = icmp eq ptr %b, null
  br i1 %is_null, label %empty, label %dup

empty:
  %e = call ptr @__i_strdup(ptr null)
  ret ptr %e

dup:
  %d = call ptr @__i_strdup(ptr %b)
  ret ptr %d
}
"#;

pub const STR_CONTAINS_IR: &str = r#"
define internal i1 @__i_str_contains(ptr %s, ptr %sub) {
entry:
  %sub_len = call i64 @strlen(ptr %sub)
  %empty = icmp eq i64 %sub_len, 0
  br i1 %empty, label %ret_true, label %search

ret_true:
  ret i1 true

search:
  %p = call ptr @strstr(ptr %s, ptr %sub)
  %ok = icmp ne ptr %p, null
  ret i1 %ok
}
"#;

pub const STR_STARTS_WITH_IR: &str = r#"
define internal i1 @__i_str_starts_with(ptr %s, ptr %prefix) {
entry:
  %plen = call i64 @strlen(ptr %prefix)
  %slen = call i64 @strlen(ptr %s)
  %too_long = icmp sgt i64 %plen, %slen
  br i1 %too_long, label %no, label %cmp

no:
  ret i1 false

cmp:
  %c = call i32 @strncmp(ptr %s, ptr %prefix, i64 %plen)
  %ok = icmp eq i32 %c, 0
  ret i1 %ok
}
"#;

pub const STR_ENDS_WITH_IR: &str = r#"
define internal i1 @__i_str_ends_with(ptr %s, ptr %suffix) {
entry:
  %xlen = call i64 @strlen(ptr %suffix)
  %slen = call i64 @strlen(ptr %s)
  %too_long = icmp sgt i64 %xlen, %slen
  br i1 %too_long, label %no, label %cmp

no:
  ret i1 false

cmp:
  %off = sub i64 %slen, %xlen
  %tail = getelementptr inbounds i8, ptr %s, i64 %off
  %c = call i32 @strncmp(ptr %tail, ptr %suffix, i64 %xlen)
  %ok = icmp eq i32 %c, 0
  ret i1 %ok
}
"#;

pub const STR_TRIM_IR: &str = r#"
define internal i1 @__i_is_ws(i8 %ch) {
entry:
  %a = icmp eq i8 %ch, 32
  %b = icmp eq i8 %ch, 9
  %c = icmp eq i8 %ch, 10
  %d = icmp eq i8 %ch, 13
  %ab = or i1 %a, %b
  %cd = or i1 %c, %d
  %r = or i1 %ab, %cd
  ret i1 %r
}

define internal ptr @__i_str_trim(ptr %s) {
entry:
  %start = alloca i64
  %end = alloca i64
  %len = call i64 @strlen(ptr %s)
  store i64 0, ptr %start
  store i64 %len, ptr %end
  br label %lcond

lcond:
  %st = load i64, ptr %start
  %en = load i64, ptr %end
  %lt = icmp slt i64 %st, %en
  br i1 %lt, label %lbody, label %rcond

lbody:
  %lp = getelementptr inbounds i8, ptr %s, i64 %st
  %lc = load i8, ptr %lp
  %lws = call i1 @__i_is_ws(i8 %lc)
  br i1 %lws, label %linc, label %rcond

linc:
  %st2 = add i64 %st, 1
  store i64 %st2, ptr %start
  br label %lcond

rcond:
  %st_r = load i64, ptr %start
  %en_r = load i64, ptr %end
  %gt = icmp sgt i64 %en_r, %st_r
  br i1 %gt, label %rbody, label %done

rbody:
  %prev = sub i64 %en_r, 1
  %rp = getelementptr inbounds i8, ptr %s, i64 %prev
  %rc = load i8, ptr %rp
  %rws = call i1 @__i_is_ws(i8 %rc)
  br i1 %rws, label %rdec, label %done

rdec:
  store i64 %prev, ptr %end
  br label %rcond

done:
  %fs = load i64, ptr %start
  %fe = load i64, ptr %end
  %olen = sub i64 %fe, %fs
  %sz = add i64 %olen, 1
  %buf = call ptr @malloc(i64 %sz)
  %src = getelementptr inbounds i8, ptr %s, i64 %fs
  %ig = call ptr @memcpy(ptr %buf, ptr %src, i64 %olen)
  %nul = getelementptr inbounds i8, ptr %buf, i64 %olen
  store i8 0, ptr %nul
  ret ptr %buf
}
"#;

pub const STR_REPLACE_IR: &str = r#"
define internal ptr @__i_str_replace(ptr %s, ptr %old, ptr %new) {
entry:
  %count = alloca i64
  %cur = alloca ptr
  %out_pos = alloca i64
  %old_len = call i64 @strlen(ptr %old)
  %is_empty = icmp eq i64 %old_len, 0
  br i1 %is_empty, label %ret_copy, label %start

ret_copy:
  %cp = call ptr @__i_strdup(ptr %s)
  ret ptr %cp

start:
  %new_len = call i64 @strlen(ptr %new)
  %s_len = call i64 @strlen(ptr %s)
  store i64 0, ptr %count
  store ptr %s, ptr %cur
  br label %cnt_loop

cnt_loop:
  %cp1 = load ptr, ptr %cur
  %hit = call ptr @strstr(ptr %cp1, ptr %old)
  %has = icmp ne ptr %hit, null
  br i1 %has, label %cnt_inc, label %alloc

cnt_inc:
  %c0 = load i64, ptr %count
  %c1 = add i64 %c0, 1
  store i64 %c1, ptr %count
  %adv = getelementptr inbounds i8, ptr %hit, i64 %old_len
  store ptr %adv, ptr %cur
  br label %cnt_loop

alloc:
  %nc = load i64, ptr %count
  %diff = sub i64 %new_len, %old_len
  %delta = mul i64 %nc, %diff
  %out_len = add i64 %s_len, %delta
  %alloc_sz = add i64 %out_len, 1
  %buf = call ptr @malloc(i64 %alloc_sz)
  store ptr %s, ptr %cur
  store i64 0, ptr %out_pos
  br label %rep_loop

rep_loop:
  %rp = load ptr, ptr %cur
  %rh = call ptr @strstr(ptr %rp, ptr %old)
  %rhas = icmp ne ptr %rh, null
  br i1 %rhas, label %rep_hit, label %rep_tail

rep_hit:
  %rh_i = ptrtoint ptr %rh to i64
  %rp_i = ptrtoint ptr %rp to i64
  %pre_len = sub i64 %rh_i, %rp_i
  %op0 = load i64, ptr %out_pos
  %dst0 = getelementptr inbounds i8, ptr %buf, i64 %op0
  %ig1 = call ptr @memcpy(ptr %dst0, ptr %rp, i64 %pre_len)
  %op1 = add i64 %op0, %pre_len
  %dst1 = getelementptr inbounds i8, ptr %buf, i64 %op1
  %ig2 = call ptr @memcpy(ptr %dst1, ptr %new, i64 %new_len)
  %op2 = add i64 %op1, %new_len
  store i64 %op2, ptr %out_pos
  %nadv = getelementptr inbounds i8, ptr %rh, i64 %old_len
  store ptr %nadv, ptr %cur
  br label %rep_loop

rep_tail:
  %tail_len = call i64 @strlen(ptr %rp)
  %opt = load i64, ptr %out_pos
  %dstt = getelementptr inbounds i8, ptr %buf, i64 %opt
  %ig3 = call ptr @memcpy(ptr %dstt, ptr %rp, i64 %tail_len)
  %end_off = add i64 %opt, %tail_len
  %endp = getelementptr inbounds i8, ptr %buf, i64 %end_off
  store i8 0, ptr %endp
  ret ptr %buf
}
"#;

pub const STR_SPLIT_IR: &str = r#"
define internal void @__i_list_push_ptr(ptr %list_slot, ptr %item) {
entry:
  %data_pp = getelementptr inbounds %struct.IList, ptr %list_slot, i32 0, i32 0
  %len_p = getelementptr inbounds %struct.IList, ptr %list_slot, i32 0, i32 1
  %cap_p = getelementptr inbounds %struct.IList, ptr %list_slot, i32 0, i32 2
  %len = load i64, ptr %len_p
  %cap = load i64, ptr %cap_p
  %full = icmp sge i64 %len, %cap
  br i1 %full, label %grow, label %store

grow:
  %is_z = icmp eq i64 %cap, 0
  %c2 = mul i64 %cap, 2
  %ncap = select i1 %is_z, i64 8, i64 %c2
  %bytes = mul i64 %ncap, 8
  %old = load ptr, ptr %data_pp
  %nb = call ptr @realloc(ptr %old, i64 %bytes)
  store ptr %nb, ptr %data_pp
  store i64 %ncap, ptr %cap_p
  br label %store

store:
  %data = load ptr, ptr %data_pp
  %slot = getelementptr inbounds ptr, ptr %data, i64 %len
  store ptr %item, ptr %slot
  %nlen = add i64 %len, 1
  store i64 %nlen, ptr %len_p
  ret void
}

define internal %struct.IList @__i_str_split(ptr %s, ptr %delim) {
entry:
  %list = alloca %struct.IList
  %cur = alloca ptr
  store %struct.IList zeroinitializer, ptr %list
  %dlen = call i64 @strlen(ptr %delim)
  %empty_d = icmp eq i64 %dlen, 0
  br i1 %empty_d, label %single, label %loop_init

single:
  %only = call ptr @__i_strdup(ptr %s)
  call void @__i_list_push_ptr(ptr %list, ptr %only)
  %res_s = load %struct.IList, ptr %list
  ret %struct.IList %res_s

loop_init:
  store ptr %s, ptr %cur
  br label %loop

loop:
  %cp = load ptr, ptr %cur
  %hit = call ptr @strstr(ptr %cp, ptr %delim)
  %has = icmp ne ptr %hit, null
  br i1 %has, label %split_hit, label %tail

split_hit:
  %hi = ptrtoint ptr %hit to i64
  %ci = ptrtoint ptr %cp to i64
  %plen = sub i64 %hi, %ci
  %psz = add i64 %plen, 1
  %part = call ptr @malloc(i64 %psz)
  %ig1 = call ptr @memcpy(ptr %part, ptr %cp, i64 %plen)
  %pn = getelementptr inbounds i8, ptr %part, i64 %plen
  store i8 0, ptr %pn
  call void @__i_list_push_ptr(ptr %list, ptr %part)
  %next = getelementptr inbounds i8, ptr %hit, i64 %dlen
  store ptr %next, ptr %cur
  br label %loop

tail:
  %tcopy = call ptr @__i_strdup(ptr %cp)
  call void @__i_list_push_ptr(ptr %list, ptr %tcopy)
  %res = load %struct.IList, ptr %list
  ret %struct.IList %res
}
"#;

pub const MATCH_PATTERN_IR: &str = r#"
define internal i1 @__i_glob_from(ptr %text, i64 %tlen, i64 %tstart, ptr %pat, i64 %plen, i1 %end_anchor) {
entry:
  %ti = alloca i64
  %pi = alloca i64
  %star_p = alloca i64
  %star_t = alloca i64
  store i64 %tstart, ptr %ti
  store i64 0, ptr %pi
  store i64 -1, ptr %star_p
  store i64 0, ptr %star_t
  br label %loop

loop:
  %t = load i64, ptr %ti
  %p = load i64, ptr %pi
  %t_more = icmp slt i64 %t, %tlen
  %p_more = icmp slt i64 %p, %plen
  br i1 %p_more, label %check_p, label %pat_done

check_p:
  %pp = getelementptr inbounds i8, ptr %pat, i64 %p
  %pc = load i8, ptr %pp
  %is_star = icmp eq i8 %pc, 42
  br i1 %is_star, label %handle_star, label %need_char

handle_star:
  store i64 %p, ptr %star_p
  store i64 %t, ptr %star_t
  %p1 = add i64 %p, 1
  store i64 %p1, ptr %pi
  br label %loop

need_char:
  br i1 %t_more, label %match_char, label %backtrack

match_char:
  %tp = getelementptr inbounds i8, ptr %text, i64 %t
  %tc = load i8, ptr %tp
  %is_q = icmp eq i8 %pc, 63
  %is_eq = icmp eq i8 %pc, %tc
  %ok_c = or i1 %is_q, %is_eq
  br i1 %ok_c, label %advance_both, label %backtrack

advance_both:
  %t_next = add i64 %t, 1
  %p_next = add i64 %p, 1
  store i64 %t_next, ptr %ti
  store i64 %p_next, ptr %pi
  br label %loop

backtrack:
  %sp = load i64, ptr %star_p
  %has_star = icmp sge i64 %sp, 0
  br i1 %has_star, label %retry_star, label %fail

retry_star:
  %st = load i64, ptr %star_t
  %st_more = icmp slt i64 %st, %tlen
  br i1 %st_more, label %do_retry, label %fail

do_retry:
  %st1 = add i64 %st, 1
  store i64 %st1, ptr %star_t
  store i64 %st1, ptr %ti
  %sp1 = add i64 %sp, 1
  store i64 %sp1, ptr %pi
  br label %loop

pat_done:
  br i1 %end_anchor, label %check_end, label %succeed

check_end:
  %at_end = icmp eq i64 %t, %tlen
  br i1 %at_end, label %succeed, label %backtrack

succeed:
  ret i1 true

fail:
  ret i1 false
}

define internal i1 @__i_match_pattern(ptr %text, ptr %pattern) {
entry:
  %off = alloca i64
  %tlen = call i64 @strlen(ptr %text)
  %plen0 = call i64 @strlen(ptr %pattern)
  %has_p0 = icmp sgt i64 %plen0, 0
  br i1 %has_p0, label %chk_start, label %empty_pat

empty_pat:
  ret i1 true

chk_start:
  %p0 = load i8, ptr %pattern
  %start_anchor = icmp eq i8 %p0, 94
  %pat_off = select i1 %start_anchor, i64 1, i64 0
  %pat_s = getelementptr inbounds i8, ptr %pattern, i64 %pat_off
  %plen1 = sub i64 %plen0, %pat_off
  %has_p1 = icmp sgt i64 %plen1, 0
  br i1 %has_p1, label %chk_end, label %no_end

chk_end:
  %last_i = sub i64 %plen1, 1
  %last_p = getelementptr inbounds i8, ptr %pat_s, i64 %last_i
  %last_c = load i8, ptr %last_p
  %end_anchor = icmp eq i8 %last_c, 36
  %plen2 = select i1 %end_anchor, i64 %last_i, i64 %plen1
  br label %run

no_end:
  br label %run

run:
  %ea = phi i1 [ %end_anchor, %chk_end ], [ false, %no_end ]
  %eff_plen = phi i64 [ %plen2, %chk_end ], [ 0, %no_end ]
  br i1 %start_anchor, label %anchored, label %scan_init

anchored:
  %m0 = call i1 @__i_glob_from(ptr %text, i64 %tlen, i64 0, ptr %pat_s, i64 %eff_plen, i1 %ea)
  ret i1 %m0

scan_init:
  store i64 0, ptr %off
  br label %scan_loop

scan_loop:
  %co = load i64, ptr %off
  %in_range = icmp sle i64 %co, %tlen
  br i1 %in_range, label %scan_try, label %scan_fail

scan_try:
  %ok = call i1 @__i_glob_from(ptr %text, i64 %tlen, i64 %co, ptr %pat_s, i64 %eff_plen, i1 %ea)
  br i1 %ok, label %scan_ok, label %scan_next

scan_ok:
  ret i1 true

scan_next:
  %no = add i64 %co, 1
  store i64 %no, ptr %off
  br label %scan_loop

scan_fail:
  ret i1 false
}
"#;

pub const JSON_ESCAPE_IR: &str = r#"
define internal ptr @__i_json_escape(ptr %s) {
entry:
  %len = call i64 @strlen(ptr %s)
  %cap_m = mul i64 %len, 2
  %cap = add i64 %cap_m, 16
  %buf = call ptr @malloc(i64 %cap)
  %i = alloca i64
  %o = alloca i64
  store i64 0, ptr %i
  store i64 0, ptr %o
  br label %loop

loop:
  %ci = load i64, ptr %i
  %more = icmp slt i64 %ci, %len
  br i1 %more, label %body, label %done

body:
  %sp = getelementptr inbounds i8, ptr %s, i64 %ci
  %ch = load i8, ptr %sp
  %co = load i64, ptr %o
  %is_q = icmp eq i8 %ch, 34
  br i1 %is_q, label %esc_q, label %chk_bs

esc_q:
  %dpq0 = getelementptr inbounds i8, ptr %buf, i64 %co
  store i8 92, ptr %dpq0
  %coq1 = add i64 %co, 1
  %dpq1 = getelementptr inbounds i8, ptr %buf, i64 %coq1
  store i8 34, ptr %dpq1
  %coq2 = add i64 %co, 2
  store i64 %coq2, ptr %o
  br label %step

chk_bs:
  %is_bs = icmp eq i8 %ch, 92
  br i1 %is_bs, label %esc_bs, label %chk_nl

esc_bs:
  %dpb0 = getelementptr inbounds i8, ptr %buf, i64 %co
  store i8 92, ptr %dpb0
  %cob1 = add i64 %co, 1
  %dpb1 = getelementptr inbounds i8, ptr %buf, i64 %cob1
  store i8 92, ptr %dpb1
  %cob2 = add i64 %co, 2
  store i64 %cob2, ptr %o
  br label %step

chk_nl:
  %is_nl = icmp eq i8 %ch, 10
  br i1 %is_nl, label %esc_nl, label %chk_cr

esc_nl:
  %dpn0 = getelementptr inbounds i8, ptr %buf, i64 %co
  store i8 92, ptr %dpn0
  %con1 = add i64 %co, 1
  %dpn1 = getelementptr inbounds i8, ptr %buf, i64 %con1
  store i8 110, ptr %dpn1
  %con2 = add i64 %co, 2
  store i64 %con2, ptr %o
  br label %step

chk_cr:
  %is_cr = icmp eq i8 %ch, 13
  br i1 %is_cr, label %esc_cr, label %chk_tab

esc_cr:
  %dpr0 = getelementptr inbounds i8, ptr %buf, i64 %co
  store i8 92, ptr %dpr0
  %cor1 = add i64 %co, 1
  %dpr1 = getelementptr inbounds i8, ptr %buf, i64 %cor1
  store i8 114, ptr %dpr1
  %cor2 = add i64 %co, 2
  store i64 %cor2, ptr %o
  br label %step

chk_tab:
  %is_tab = icmp eq i8 %ch, 9
  br i1 %is_tab, label %esc_tab, label %plain

esc_tab:
  %dpt0 = getelementptr inbounds i8, ptr %buf, i64 %co
  store i8 92, ptr %dpt0
  %cot1 = add i64 %co, 1
  %dpt1 = getelementptr inbounds i8, ptr %buf, i64 %cot1
  store i8 116, ptr %dpt1
  %cot2 = add i64 %co, 2
  store i64 %cot2, ptr %o
  br label %step

plain:
  %dp = getelementptr inbounds i8, ptr %buf, i64 %co
  store i8 %ch, ptr %dp
  %co1 = add i64 %co, 1
  store i64 %co1, ptr %o
  br label %step

step:
  %ni = add i64 %ci, 1
  store i64 %ni, ptr %i
  br label %loop

done:
  %fo = load i64, ptr %o
  %endp = getelementptr inbounds i8, ptr %buf, i64 %fo
  store i8 0, ptr %endp
  ret ptr %buf
}
"#;

pub const JSON_GET_IR: &str = r#"
@__i_err_inv_json = private unnamed_addr constant [13 x i8] c"invalid json\00"
@__i_err_no_key = private unnamed_addr constant [14 x i8] c"key not found\00"

define internal i64 @__i_json_skip_ws(ptr %s, i64 %pos, i64 %len) {
entry:
  %p = alloca i64
  store i64 %pos, ptr %p
  br label %loop

loop:
  %cp = load i64, ptr %p
  %ok = icmp slt i64 %cp, %len
  br i1 %ok, label %chk, label %done

chk:
  %ptr = getelementptr inbounds i8, ptr %s, i64 %cp
  %ch = load i8, ptr %ptr
  %w1 = icmp eq i8 %ch, 32
  %w2 = icmp eq i8 %ch, 9
  %w3 = icmp eq i8 %ch, 10
  %w4 = icmp eq i8 %ch, 13
  %w12 = or i1 %w1, %w2
  %w34 = or i1 %w3, %w4
  %ws = or i1 %w12, %w34
  br i1 %ws, label %inc, label %done

inc:
  %np = add i64 %cp, 1
  store i64 %np, ptr %p
  br label %loop

done:
  ret i64 %cp
}

define internal { i1, ptr, ptr } @__i_json_get(ptr %json, ptr %key) {
entry:
  %pos = alloca i64
  %oi = alloca i64
  %depth = alloca i64
  %in_s = alloca i1
  %jlen = call i64 @strlen(ptr %json)
  %klen = call i64 @strlen(ptr %key)
  %p0 = call i64 @__i_json_skip_ws(ptr %json, i64 0, i64 %jlen)
  %has0 = icmp slt i64 %p0, %jlen
  br i1 %has0, label %chk_open, label %err_invalid

chk_open:
  %optr = getelementptr inbounds i8, ptr %json, i64 %p0
  %och = load i8, ptr %optr
  %is_obj = icmp eq i8 %och, 123
  br i1 %is_obj, label %after_open, label %err_invalid

after_open:
  %p1 = add i64 %p0, 1
  store i64 %p1, ptr %pos
  br label %field_loop

field_loop:
  %cur0 = load i64, ptr %pos
  %cur = call i64 @__i_json_skip_ws(ptr %json, i64 %cur0, i64 %jlen)
  %inb = icmp slt i64 %cur, %jlen
  br i1 %inb, label %chk_key, label %err_invalid

chk_key:
  %kp0 = getelementptr inbounds i8, ptr %json, i64 %cur
  %kc0 = load i8, ptr %kp0
  %is_end = icmp eq i8 %kc0, 125
  br i1 %is_end, label %err_missing, label %chk_quote

chk_quote:
  %is_q = icmp eq i8 %kc0, 34
  br i1 %is_q, label %read_key, label %err_invalid

read_key:
  %ks = add i64 %cur, 1
  store i64 %ks, ptr %pos
  br label %key_scan

key_scan:
  %ki = load i64, ptr %pos
  %ki_ok = icmp slt i64 %ki, %jlen
  br i1 %ki_ok, label %key_ch, label %err_invalid

key_ch:
  %kcp = getelementptr inbounds i8, ptr %json, i64 %ki
  %kc = load i8, ptr %kcp
  %keq_q = icmp eq i8 %kc, 34
  br i1 %keq_q, label %key_end, label %key_esc

key_esc:
  %keq_bs = icmp eq i8 %kc, 92
  %kstep = select i1 %keq_bs, i64 2, i64 1
  %knext = add i64 %ki, %kstep
  store i64 %knext, ptr %pos
  br label %key_scan

key_end:
  %cur_klen = sub i64 %ki, %ks
  %after_kq = add i64 %ki, 1
  %colon_p = call i64 @__i_json_skip_ws(ptr %json, i64 %after_kq, i64 %jlen)
  %has_col = icmp slt i64 %colon_p, %jlen
  br i1 %has_col, label %chk_colon, label %err_invalid

chk_colon:
  %colptr = getelementptr inbounds i8, ptr %json, i64 %colon_p
  %colc = load i8, ptr %colptr
  %is_col = icmp eq i8 %colc, 58
  br i1 %is_col, label %after_colon, label %err_invalid

after_colon:
  %v0 = add i64 %colon_p, 1
  %vs = call i64 @__i_json_skip_ws(ptr %json, i64 %v0, i64 %jlen)
  %has_v = icmp slt i64 %vs, %jlen
  br i1 %has_v, label %chk_match, label %err_invalid

chk_match:
  %same_len = icmp eq i64 %cur_klen, %klen
  br i1 %same_len, label %cmp_key, label %skip_val_init

cmp_key:
  %kstart_ptr = getelementptr inbounds i8, ptr %json, i64 %ks
  %kcmp = call i32 @strncmp(ptr %kstart_ptr, ptr %key, i64 %klen)
  %matched = icmp eq i32 %kcmp, 0
  br i1 %matched, label %extract_val, label %skip_val_init

extract_val:
  %vp0 = getelementptr inbounds i8, ptr %json, i64 %vs
  %vc0 = load i8, ptr %vp0
  %val_is_str = icmp eq i8 %vc0, 34
  br i1 %val_is_str, label %ext_str_init, label %ext_raw_init

ext_str_init:
  %es = add i64 %vs, 1
  %out_b = call ptr @malloc(i64 %jlen)
  store i64 %es, ptr %pos
  store i64 0, ptr %oi
  br label %ext_str_loop

ext_str_loop:
  %si = load i64, ptr %pos
  %si_ok = icmp slt i64 %si, %jlen
  br i1 %si_ok, label %ext_str_ch, label %err_invalid

ext_str_ch:
  %scp = getelementptr inbounds i8, ptr %json, i64 %si
  %sc = load i8, ptr %scp
  %s_end = icmp eq i8 %sc, 34
  br i1 %s_end, label %ext_str_done, label %ext_str_esc

ext_str_esc:
  %s_bs = icmp eq i8 %sc, 92
  br i1 %s_bs, label %ext_do_esc, label %ext_plain

ext_do_esc:
  %si1 = add i64 %si, 1
  %si1_ok = icmp slt i64 %si1, %jlen
  br i1 %si1_ok, label %ext_esc_ch, label %err_invalid

ext_esc_ch:
  %ep = getelementptr inbounds i8, ptr %json, i64 %si1
  %ec = load i8, ptr %ep
  %en_is = icmp eq i8 %ec, 110
  %er_is = icmp eq i8 %ec, 114
  %et_is = icmp eq i8 %ec, 116
  %mv0 = select i1 %et_is, i8 9, i8 %ec
  %mv1 = select i1 %er_is, i8 13, i8 %mv0
  %mv2 = select i1 %en_is, i8 10, i8 %mv1
  %oo_e = load i64, ptr %oi
  %odp_e = getelementptr inbounds i8, ptr %out_b, i64 %oo_e
  store i8 %mv2, ptr %odp_e
  %oo_e1 = add i64 %oo_e, 1
  store i64 %oo_e1, ptr %oi
  %si2 = add i64 %si, 2
  store i64 %si2, ptr %pos
  br label %ext_str_loop

ext_plain:
  %oo_p = load i64, ptr %oi
  %odp_p = getelementptr inbounds i8, ptr %out_b, i64 %oo_p
  store i8 %sc, ptr %odp_p
  %oo_p1 = add i64 %oo_p, 1
  store i64 %oo_p1, ptr %oi
  %si_p1 = add i64 %si, 1
  store i64 %si_p1, ptr %pos
  br label %ext_str_loop

ext_str_done:
  %fo = load i64, ptr %oi
  %fnul = getelementptr inbounds i8, ptr %out_b, i64 %fo
  store i8 0, ptr %fnul
  %ok_s0 = insertvalue { i1, ptr, ptr } undef, i1 true, 0
  %ok_s1 = insertvalue { i1, ptr, ptr } %ok_s0, ptr %out_b, 1
  %ok_s2 = insertvalue { i1, ptr, ptr } %ok_s1, ptr null, 2
  ret { i1, ptr, ptr } %ok_s2

ext_raw_init:
  store i64 %vs, ptr %pos
  br label %ext_raw_loop

ext_raw_loop:
  %ri = load i64, ptr %pos
  %ri_ok = icmp slt i64 %ri, %jlen
  br i1 %ri_ok, label %ext_raw_ch, label %ext_raw_done

ext_raw_ch:
  %rcp = getelementptr inbounds i8, ptr %json, i64 %ri
  %rc = load i8, ptr %rcp
  %r1 = icmp eq i8 %rc, 44
  %r2 = icmp eq i8 %rc, 125
  %r3 = icmp eq i8 %rc, 32
  %r4 = icmp eq i8 %rc, 9
  %r5 = icmp eq i8 %rc, 10
  %r6 = icmp eq i8 %rc, 13
  %r12 = or i1 %r1, %r2
  %r34 = or i1 %r3, %r4
  %r56 = or i1 %r5, %r6
  %r1234 = or i1 %r12, %r34
  %rstop = or i1 %r1234, %r56
  br i1 %rstop, label %ext_raw_done, label %ext_raw_inc

ext_raw_inc:
  %rn = add i64 %ri, 1
  store i64 %rn, ptr %pos
  br label %ext_raw_loop

ext_raw_done:
  %rlen = sub i64 %ri, %vs
  %rsz = add i64 %rlen, 1
  %rbuf = call ptr @malloc(i64 %rsz)
  %rsrc = getelementptr inbounds i8, ptr %json, i64 %vs
  %rig = call ptr @memcpy(ptr %rbuf, ptr %rsrc, i64 %rlen)
  %rnul = getelementptr inbounds i8, ptr %rbuf, i64 %rlen
  store i8 0, ptr %rnul
  %ok_r0 = insertvalue { i1, ptr, ptr } undef, i1 true, 0
  %ok_r1 = insertvalue { i1, ptr, ptr } %ok_r0, ptr %rbuf, 1
  %ok_r2 = insertvalue { i1, ptr, ptr } %ok_r1, ptr null, 2
  ret { i1, ptr, ptr } %ok_r2

skip_val_init:
  store i64 0, ptr %depth
  store i1 false, ptr %in_s
  store i64 %vs, ptr %pos
  br label %skip_loop

skip_loop:
  %wi = load i64, ptr %pos
  %wi_ok = icmp slt i64 %wi, %jlen
  br i1 %wi_ok, label %skip_ch, label %err_invalid

skip_ch:
  %wcp = getelementptr inbounds i8, ptr %json, i64 %wi
  %wc = load i8, ptr %wcp
  %wis = load i1, ptr %in_s
  br i1 %wis, label %skip_in_str, label %skip_out_str

skip_in_str:
  %wq = icmp eq i8 %wc, 34
  br i1 %wq, label %skip_end_str, label %skip_esc_str

skip_end_str:
  store i1 false, ptr %in_s
  %wn1 = add i64 %wi, 1
  store i64 %wn1, ptr %pos
  br label %skip_loop

skip_esc_str:
  %wbs = icmp eq i8 %wc, 92
  %wst = select i1 %wbs, i64 2, i64 1
  %wn2 = add i64 %wi, %wst
  store i64 %wn2, ptr %pos
  br label %skip_loop

skip_out_str:
  %wq2 = icmp eq i8 %wc, 34
  br i1 %wq2, label %skip_start_str, label %skip_chk_nest

skip_start_str:
  store i1 true, ptr %in_s
  %wn3 = add i64 %wi, 1
  store i64 %wn3, ptr %pos
  br label %skip_loop

skip_chk_nest:
  %wob = icmp eq i8 %wc, 123
  %woa = icmp eq i8 %wc, 91
  %wopen = or i1 %wob, %woa
  br i1 %wopen, label %skip_inc_d, label %skip_chk_close

skip_inc_d:
  %wd0 = load i64, ptr %depth
  %wd1 = add i64 %wd0, 1
  store i64 %wd1, ptr %depth
  %wn4 = add i64 %wi, 1
  store i64 %wn4, ptr %pos
  br label %skip_loop

skip_chk_close:
  %wcb = icmp eq i8 %wc, 125
  %wca = icmp eq i8 %wc, 93
  %wclose = or i1 %wcb, %wca
  br i1 %wclose, label %skip_on_close, label %skip_chk_comma

skip_on_close:
  %wdc = load i64, ptr %depth
  %wdz = icmp eq i64 %wdc, 0
  br i1 %wdz, label %err_missing, label %skip_dec_d

skip_dec_d:
  %wdn = sub i64 %wdc, 1
  store i64 %wdn, ptr %depth
  %wn5 = add i64 %wi, 1
  store i64 %wn5, ptr %pos
  br label %skip_loop

skip_chk_comma:
  %wdm = load i64, ptr %depth
  %wcm = icmp eq i8 %wc, 44
  %wdmz = icmp eq i64 %wdm, 0
  %wsep = and i1 %wcm, %wdmz
  br i1 %wsep, label %next_field, label %skip_step

skip_step:
  %wn6 = add i64 %wi, 1
  store i64 %wn6, ptr %pos
  br label %skip_loop

next_field:
  %nf = add i64 %wi, 1
  store i64 %nf, ptr %pos
  br label %field_loop

err_invalid:
  %ie_ptr = getelementptr inbounds [13 x i8], ptr @__i_err_inv_json, i64 0, i64 0
  %ie0 = insertvalue { i1, ptr, ptr } undef, i1 false, 0
  %ie1 = insertvalue { i1, ptr, ptr } %ie0, ptr null, 1
  %ie2 = insertvalue { i1, ptr, ptr } %ie1, ptr %ie_ptr, 2
  ret { i1, ptr, ptr } %ie2

err_missing:
  %mk_ptr = getelementptr inbounds [14 x i8], ptr @__i_err_no_key, i64 0, i64 0
  %mk0 = insertvalue { i1, ptr, ptr } undef, i1 false, 0
  %mk1 = insertvalue { i1, ptr, ptr } %mk0, ptr null, 1
  %mk2 = insertvalue { i1, ptr, ptr } %mk1, ptr %mk_ptr, 2
  ret { i1, ptr, ptr } %mk2
}
"#;
