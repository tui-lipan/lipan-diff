// Minimal host interface for Git v2.56.1's standalone xdiff sources.
// The comparison uses neither Git's allocator wrappers nor -I regex filters.
#pragma once
#include <ctype.h>
#include <stdbool.h>
#include <stddef.h>
#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define xmalloc malloc
#define xcalloc calloc
#define xrealloc realloc
#define UNUSED
#define BUG(...) abort()
typedef struct unused_regex regex_t;
typedef int regmatch_t;
#define regexec_buf(...) (abort(), 1)

// Match Git's locale-independent whitespace classification.
static inline int isspace_git(unsigned char c)
{
    return c == ' ' || c == '\t' || c == '\n' || c == '\r';
}
#undef isspace
#define isspace(c) isspace_git(c)

static inline int signed_add_overflows(long a, long b)
{
    return b > 0 ? a > LONG_MAX - b : a < LONG_MIN - b;
}
