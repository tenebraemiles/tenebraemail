#pragma once

#ifdef __cplusplus
extern "C" {
#endif

void tenebrae_pre_init_qt(void);
void tenebrae_init_kde_frameworks(const char* app_name, const char* version);
void tenebrae_attach_kde_qml_context(void* qml_engine_ptr);
int tenebrae_run_qt_app(
    int argc,
    char** argv,
    const char* app_name,
    const char* version,
    const char* main_qml_url
);
void tenebrae_send_kde_notification(const char* title, const char* body);
bool tenebrae_open_external_url(const char* url);
bool tenebrae_has_kf6(void);
void tenebrae_apply_palette(
    bool follow_system,
    const char* window_bg,
    const char* view_bg,
    const char* alternate_bg,
    const char* text,
    const char* muted_text,
    const char* accent,
    const char* accent_text
);

#ifdef __cplusplus
}
#endif
