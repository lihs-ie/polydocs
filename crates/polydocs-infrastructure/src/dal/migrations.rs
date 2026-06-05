pub const V001_INIT: &str = include_str!("migrations/V001__init.sql");
pub const V002_METRICS_EVENT_TYPE_EXPAND: &str =
    include_str!("migrations/V002__metrics_event_type_expand.sql");
pub const V003_LIBRARY_DISPLAY_NAME: &str =
    include_str!("migrations/V003__library_display_name.sql");
pub const V004_DOCUMENTS_VEC_DELETE_TRIGGER: &str =
    include_str!("migrations/V004__documents_vec_delete_trigger.sql");
pub const V005_DOCUMENTS_LIBRARY_PATH_INDEX: &str =
    include_str!("migrations/V005__documents_library_path_index.sql");
pub const V006_LIBRARY_DESCRIPTION_KEYWORDS: &str =
    include_str!("migrations/V006__library_description_keywords.sql");
pub const V007_DOCUMENTS_FTS_FUNCTION_SIGNATURES: &str =
    include_str!("migrations/V007__documents_fts_function_signatures.sql");
pub const V008_LIBRARY_STALENESS: &str = include_str!("migrations/V008__library_staleness.sql");
pub const V009_CHUNK_LANGUAGE_PRESERVE: &str =
    include_str!("migrations/V009__chunk_language_preserve.sql");
