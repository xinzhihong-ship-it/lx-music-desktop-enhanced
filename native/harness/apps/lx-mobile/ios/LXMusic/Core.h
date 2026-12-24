// The player, written in Rust: see apps/lx-mobile/src/ios.rs.
// Texts are UTF-8. Those that come back belong to the caller, who gives them to `lx_free`. `!` at the
// beginning of an answer means that it did not work, and why.
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

char *lx_start(const char *data, const char *cache, const char *home, const char *music);
char *lx_act(const char *command);
char *lx_sound(bool on);
char *lx_state(uint32_t limit, bool fresh);
uint8_t *lx_cover(uint32_t *width, uint32_t *height);
void lx_free_cover(uint8_t *points, size_t size);
char *lx_browse(const char *list);
char *lx_play(const char *song);
void lx_folders(const char *all);
char *lx_say(const char *locale, const char *texts);
void lx_stop(void);
void lx_free(char *text);
