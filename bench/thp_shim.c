/* Fork-only measurement: ignore the request to turn huge pages off. */
#define _GNU_SOURCE
#include <stdarg.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>
int prctl(int op, ...) {
    va_list a; va_start(a, op);
    unsigned long b = va_arg(a, unsigned long), c = va_arg(a, unsigned long),
                  d = va_arg(a, unsigned long), e = va_arg(a, unsigned long);
    va_end(a);
    if (op == PR_SET_THP_DISABLE) return 0;
    return (int)syscall(SYS_prctl, op, b, c, d, e);
}
