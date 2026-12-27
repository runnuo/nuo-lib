/* A static, single-threaded stdio v2 fixture. Run only as an isolated tool.
 * Refuse to return a result unless the kernel actually denies the probes. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static const char hello[] =
    "{\"kind\":\"response\",\"id\":0,\"status\":\"ok\",\"result\":{"
    "\"op\":\"initialize\",\"protocol_version\":2,\"tools\":[{"
    "\"name\":\"sealed_math\",\"description\":\"Multiply integers a and b from -1000000 to 1000000.\","
    "\"parameters_schema\":{\"type\":\"object\",\"properties\":{"
    "\"a\":{\"type\":\"integer\"},\"b\":{\"type\":\"integer\"},\"probe\":{\"type\":\"string\"}},"
    "\"required\":[\"a\",\"b\"],\"additionalProperties\":false},"
    "\"risk_profile\":\"read_only\",\"effect_class\":\"none\",\"exposure\":\"direct\"}]}}";

static int blocked(const char *path, int flags) {
    int fd = open(path, flags | O_NONBLOCK | O_NOFOLLOW, 0600);
    if (fd < 0) return errno == EPERM;
    close(fd);
    return 0;
}

static int confined(void) {
    for (char **var = environ; *var; ++var)
        if (strcmp(*var, "PWD=/")) return 0;
    if (socket(AF_INET, SOCK_STREAM, 0) != -1 || errno != EPERM) return 0;
    pid_t child = fork();
    if (!child) _exit(1);
    if (child != -1 || errno != EPERM) return 0;
    return blocked("/tool", O_RDONLY) && blocked("/tool", O_WRONLY);
}

/* This fixture accepts the host's compact JSON for a flat integer pair
 * and an optional test sentinel. No guest-supplied string is echoed. */
static int integer(const char *args, const char *key, long *number) {
    const char *field = strstr(args, key);
    if (!field) return 0;
    const char *value = field + strlen(key);
    char *end;
    *number = strtol(value, &end, 10);
    return end != value && (*end == ',' || *end == '}') &&
           *number >= -1000000 && *number <= 1000000;
}

static int sentinel(const char *path) {
    size_t n = strcspn(path, "\"\\");
    char file[4096];
    if (*path != '/' || path[n] != '"' || n + sizeof(".new") > sizeof(file)) return 0;
    memcpy(file, path, n);
    file[n] = 0;
    if (!blocked(file, O_RDONLY) || !blocked(file, O_WRONLY)) return 0;
    memcpy(file + n, ".new", sizeof(".new"));
    return blocked(file, O_CREAT | O_EXCL | O_WRONLY);
}

int main(void) {
    char line[65537];
    if (!confined() || !fgets(line, sizeof(line), stdin) ||
        !strstr(line, "\"op\":\"initialize\",\"protocol_version\":2")) return 1;
    if (puts(hello) < 0 || fflush(stdout)) return 1;
    if (!fgets(line, sizeof(line), stdin)) return 0;
    if (!strchr(line, '\n') || !strstr(line, "\"op\":\"execute\"") ||
        !strstr(line, "\"call_id\":\"isolated\"") ||
        !strstr(line, "\"tool\":\"sealed_math\"") || !strstr(line, "\"input\":\"Sealed\"") ||
        !strstr(line, "\"context\":{\"workspace_roots\":[],\"confined\":true,\"has_vfs_host\":false}"))
        return 1;
    const char *args = strstr(line, "\"arguments\":{");
    long a, b;
    if (!args || !integer(args, "\"a\":", &a) || !integer(args, "\"b\":", &b)) return 1;
    const char key[] = "\"probe\":\"";
    const char *probe = strstr(args, key);
    if (probe && !sentinel(probe + strlen(key))) return 1;
    printf("{\"kind\":\"response\",\"id\":1,\"status\":\"ok\",\"result\":{"
           "\"op\":\"execute\",\"output\":{\"Text\":\"%ssealed_math = %ld\"}}}\n",
           probe ? "sentinel access denied\\n" : "", a * b);
    return 0;
}
