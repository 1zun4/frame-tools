#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>

int setenv(const char *name, const char *value, int overwrite) {
    static int (*real)(const char *, const char *, int);
    if (!real) {
        real = (int (*)(const char *, const char *, int))dlsym(RTLD_NEXT, "setenv");
    }
    const char *app_id = getenv("FRAME_TOOLS_APP_ID");
    if (app_id && (strcmp(name, "SDL_VIDEO_WAYLAND_WMCLASS") == 0 || strcmp(name, "SDL_VIDEO_X11_WMCLASS") == 0)) {
        value = app_id;
    }
    return real(name, value, overwrite);
}
