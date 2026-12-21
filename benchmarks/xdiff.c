// Standalone benchmark for an external Git checkout. Never linked into Rust.
#include <limits.h>
#ifdef _WIN32
#include <windows.h>
typedef struct unused_regex regex_t;
#else
#include <regex.h>
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "xdiff/xdiff.h"

static mmfile_t load(const char *path)
{
    FILE *f = fopen(path, "rb");
    long size;
    if (!f || fseek(f, 0, SEEK_END) || (size = ftell(f)) < 0 ||
        size > INT_MAX / 4 || fseek(f, 0, SEEK_SET))
        exit(1);
    char *data = malloc(size + 1);
    if (!data || fread(data, 1, size, f) != (size_t)size || fclose(f))
        exit(1);
    return (mmfile_t){data, size};
}

struct replay {
    mmfile_t old, new;
    long changes;
    int verify;
};

static void consume(mmfile_t *input, mmbuffer_t line)
{
    if (line.size <= 0 || line.size > input->size || memcmp(input->ptr, line.ptr, line.size))
        abort();
    input->ptr += line.size;
    input->size -= line.size;
}

// The optional third buffer is Git's missing-newline annotation.
static int emit(void *data, mmbuffer_t *parts, int n)
{
    struct replay *r = data;
    if (n < 2 || parts[0].size != 1)
        abort();
    char tag = parts[0].ptr[0];
    if (r->verify) {
        if (tag != ' ' && tag != '+' && tag != '-')
            abort();
        if (tag != '+')
            consume(&r->old, parts[1]);
        if (tag != '-')
            consume(&r->new, parts[1]);
    }
    r->changes += tag != ' ';
    return 0;
}

static int64_t now(void)
{
#ifdef _WIN32
    static LARGE_INTEGER frequency;
    LARGE_INTEGER ticks;
    if ((!frequency.QuadPart && !QueryPerformanceFrequency(&frequency)) ||
        !QueryPerformanceCounter(&ticks))
        exit(1);
    return ticks.QuadPart / frequency.QuadPart * 1000000000 +
           ticks.QuadPart % frequency.QuadPart * 1000000000 / frequency.QuadPart;
#else
    struct timespec time;
    if (clock_gettime(CLOCK_MONOTONIC, &time))
        exit(1);
    return (int64_t)time.tv_sec * 1000000000 + time.tv_nsec;
#endif
}

static int by_time(const void *a, const void *b)
{
    int64_t l = *(const int64_t *)a, r = *(const int64_t *)b;
    return (l > r) - (l < r);
}

int main(int argc, char **argv)
{
    if (argc != 4)
        return 2;
    xpparam_t params = {.flags = XDF_INDENT_HEURISTIC};
    if (!strcmp(argv[1], "git-minimal"))
        params.flags |= XDF_NEED_MINIMAL;
    else if (!strcmp(argv[1], "git-patience"))
        params.flags |= XDF_PATIENCE_DIFF;
    else if (!strcmp(argv[1], "git-histogram"))
        params.flags |= XDF_HISTOGRAM_DIFF;
    else if (strcmp(argv[1], "git-myers"))
        return 2;
    mmfile_t a = load(argv[2]), b = load(argv[3]);
    // With no changes xdiff emits no context, so this harness only
    // compares distinct inputs. Request every row, without headers.
    if (a.size == b.size && !memcmp(a.ptr, b.ptr, a.size))
        return 2;
    xdemitconf_t config = {.ctxlen = a.size + b.size, .flags = XDL_EMIT_NO_HUNK_HDR};
    int batch = a.size + b.size < 4096 ? 32 : 1;
    int64_t samples[25];
    long changes = 0;
    for (int i = -2; i < 25; ++i) {
        int64_t start = now();
        for (int j = 0; j < (i < 0 ? 1 : batch); ++j) {
            struct replay r = {a, b, 0, i == -2};
            xdemitcb_t cb = {.priv = &r, .out_line = emit};
            if (xdl_diff(&a, &b, &params, &config, &cb))
                return 1;
            if (r.verify) {
                if (r.old.size || r.new.size)
                    abort();
                changes = r.changes;
            } else if (r.changes != changes) {
                abort();
            }
        }
        int64_t elapsed = now() - start;
        if (i >= 0)
            samples[i] = elapsed;
    }
    qsort(samples, 25, sizeof(*samples), by_time);
    printf("%s %.2f us median %ld changes\n", argv[1], samples[12] / (1000. * batch), changes);
    free(a.ptr);
    free(b.ptr);
    return 0;
}
