#include <stddef.h>
#include <stdbool.h>
#include <stdint.h>

bool fei_ipad_start(const char *library);
bool fei_ipad_prepare_cloud(const char *library, const char *channel);
void fei_ipad_flush(void);
void fei_ipad_shutdown(void);
bool fei_ios_board_two_fingers(uint8_t phase, float x, float y, float next_x, float next_y, float scale);
bool fei_ios_board_pointer(uint8_t phase, uint8_t button, float x, float y, uint32_t clicks, uint32_t flags);
bool fei_ios_board_has_key_focus(void);
bool fei_ios_board_key(const char *key, uint32_t flags, bool down, bool held);
void *gpui_ios_get_window(void);
void gpui_ios_show_keyboard(void *window);
void gpui_ios_hide_keyboard(void *window);
void gpui_ios_handle_key_event(void *window, uint32_t key_code, uint32_t modifiers, bool is_key_down);
void *gpui_ios_view_controller(void *window);
void gpui_ios_layout_view(void *window);
bool gpui_ios_request_frame(void *window);
void gpui_ios_did_become_active(void *app);
void gpui_ios_will_resign_active(void *app);

size_t fei_ios_emoji_choices(const char *query, size_t section, uint8_t *out, size_t capacity);
void fei_ios_command(const char *json);
uint64_t fei_ios_publish_navigation_after_pop(void);
void fei_ios_refresh_workspace_browser(void);
void fei_ios_set_editor_input(bool active, const char *scope);
void fei_ios_presence_scene_active(bool active);

bool fei_ios_configure_library(const char *base, const char *channel);

bool fei_ios_prepare_local(void);

typedef void (*FeiPrintCompletion)(int32_t status, const char *message, const void *context);
void fei_ios_print_begin(const char *json, FeiPrintCompletion completion, const void *context);

typedef void (*FeiLibraryCompletion)(int32_t status, const char *message, const void *context);
void fei_ios_pick_library(const char *title, FeiLibraryCompletion completion, const void *context);

// Coordinates are in the GPUI editor view's logical points.
bool fei_ios_direct_control_at(float x, float y);
bool fei_ios_horizontal_scroll_at(float x, float y);
bool fei_ios_qa_horizontal_scroll(uint8_t kind, float out[5]);
uintptr_t fei_ios_qa_viewport(uint8_t *out, uintptr_t capacity);

// UIKit owns interactive vertical scroll on the iPhone document surface.
void fei_ios_enable_native_scroll(bool enabled);
void fei_ios_scroll_editor(float delta, bool top);
bool fei_ios_native_scroll_metrics(float out[2]);
bool fei_ios_native_scroll_reserved(void);
bool fei_ios_document_scroll_at(float x, float y);
void fei_handoff_receive(const char *payload);

void fei_ios_wake_collaboration(void);
void fei_ios_tracked_timers(const char *json);
