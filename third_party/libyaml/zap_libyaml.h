/* libyaml 0.2.5 parser, built into the portable runtime. */
#define YAML_DECLARE_STATIC 1
#define YAML_VERSION_STRING "0.2.5"
#define YAML_VERSION_MAJOR 0
#define YAML_VERSION_MINOR 2
#define YAML_VERSION_PATCH 5
#define yaml_alias_event_initialize zap_vendor_yaml_alias_event_initialize
#define yaml_document_add_mapping zap_vendor_yaml_document_add_mapping
#define yaml_document_add_scalar zap_vendor_yaml_document_add_scalar
#define yaml_document_add_sequence zap_vendor_yaml_document_add_sequence
#define yaml_document_append_mapping_pair zap_vendor_yaml_document_append_mapping_pair
#define yaml_document_append_sequence_item zap_vendor_yaml_document_append_sequence_item
#define yaml_document_delete zap_vendor_yaml_document_delete
#define yaml_document_end_event_initialize zap_vendor_yaml_document_end_event_initialize
#define yaml_document_get_node zap_vendor_yaml_document_get_node
#define yaml_document_get_root_node zap_vendor_yaml_document_get_root_node
#define yaml_document_initialize zap_vendor_yaml_document_initialize
#define yaml_document_start_event_initialize zap_vendor_yaml_document_start_event_initialize
#define yaml_emitter_delete zap_vendor_yaml_emitter_delete
#define yaml_emitter_initialize zap_vendor_yaml_emitter_initialize
#define yaml_emitter_set_break zap_vendor_yaml_emitter_set_break
#define yaml_emitter_set_canonical zap_vendor_yaml_emitter_set_canonical
#define yaml_emitter_set_encoding zap_vendor_yaml_emitter_set_encoding
#define yaml_emitter_set_indent zap_vendor_yaml_emitter_set_indent
#define yaml_emitter_set_output zap_vendor_yaml_emitter_set_output
#define yaml_emitter_set_output_file zap_vendor_yaml_emitter_set_output_file
#define yaml_emitter_set_output_string zap_vendor_yaml_emitter_set_output_string
#define yaml_emitter_set_unicode zap_vendor_yaml_emitter_set_unicode
#define yaml_emitter_set_width zap_vendor_yaml_emitter_set_width
#define yaml_event_delete zap_vendor_yaml_event_delete
#define yaml_free zap_vendor_yaml_free
#define yaml_get_version zap_vendor_yaml_get_version
#define yaml_get_version_string zap_vendor_yaml_get_version_string
#define yaml_malloc zap_vendor_yaml_malloc
#define yaml_mapping_end_event_initialize zap_vendor_yaml_mapping_end_event_initialize
#define yaml_mapping_start_event_initialize zap_vendor_yaml_mapping_start_event_initialize
#define yaml_parser_delete zap_vendor_yaml_parser_delete
#define yaml_parser_fetch_more_tokens zap_vendor_yaml_parser_fetch_more_tokens
#define yaml_parser_initialize zap_vendor_yaml_parser_initialize
#define yaml_parser_parse zap_vendor_yaml_parser_parse
#define yaml_parser_scan zap_vendor_yaml_parser_scan
#define yaml_parser_set_encoding zap_vendor_yaml_parser_set_encoding
#define yaml_parser_set_input zap_vendor_yaml_parser_set_input
#define yaml_parser_set_input_file zap_vendor_yaml_parser_set_input_file
#define yaml_parser_set_input_string zap_vendor_yaml_parser_set_input_string
#define yaml_parser_update_buffer zap_vendor_yaml_parser_update_buffer
#define yaml_queue_extend zap_vendor_yaml_queue_extend
#define yaml_realloc zap_vendor_yaml_realloc
#define yaml_scalar_event_initialize zap_vendor_yaml_scalar_event_initialize
#define yaml_sequence_end_event_initialize zap_vendor_yaml_sequence_end_event_initialize
#define yaml_sequence_start_event_initialize zap_vendor_yaml_sequence_start_event_initialize
#define yaml_stack_extend zap_vendor_yaml_stack_extend
#define yaml_strdup zap_vendor_yaml_strdup
#define yaml_stream_end_event_initialize zap_vendor_yaml_stream_end_event_initialize
#define yaml_stream_start_event_initialize zap_vendor_yaml_stream_start_event_initialize
#define yaml_string_extend zap_vendor_yaml_string_extend
#define yaml_string_join zap_vendor_yaml_string_join
#define yaml_token_delete zap_vendor_yaml_token_delete

#include "api.c"
#include "reader.c"
#include "scanner.c"
#include "parser.c"

/* Keep upstream scanner macros local to the amalgamation. */
#undef ALIAS_EVENT_INIT
#undef ALIAS_TOKEN_INIT
#undef ANCHOR_TOKEN_INIT
#undef AS_DIGIT
#undef AS_DIGIT_AT
#undef AS_HEX
#undef AS_HEX_AT
#undef BOM_UTF16BE
#undef BOM_UTF16LE
#undef BOM_UTF8
#undef BUFFER_DEL
#undef BUFFER_INIT
#undef CACHE
#undef CHECK
#undef CHECK_AT
#undef CLEAR
#undef COPY
#undef DEQUEUE
#undef DOCUMENT_END_EVENT_INIT
#undef DOCUMENT_INIT
#undef DOCUMENT_START_EVENT_INIT
#undef ENQUEUE
#undef EVENT_INIT
#undef INITIAL_QUEUE_SIZE
#undef INITIAL_STACK_SIZE
#undef INITIAL_STRING_SIZE
#undef INPUT_BUFFER_SIZE
#undef INPUT_RAW_BUFFER_SIZE
#undef IS_ALPHA
#undef IS_ALPHA_AT
#undef IS_ASCII
#undef IS_ASCII_AT
#undef IS_BLANK
#undef IS_BLANKZ
#undef IS_BLANKZ_AT
#undef IS_BLANK_AT
#undef IS_BOM
#undef IS_BOM_AT
#undef IS_BREAK
#undef IS_BREAKZ
#undef IS_BREAKZ_AT
#undef IS_BREAK_AT
#undef IS_CRLF
#undef IS_CRLF_AT
#undef IS_DIGIT
#undef IS_DIGIT_AT
#undef IS_HEX
#undef IS_HEX_AT
#undef IS_PRINTABLE
#undef IS_PRINTABLE_AT
#undef IS_SPACE
#undef IS_SPACEZ
#undef IS_SPACEZ_AT
#undef IS_SPACE_AT
#undef IS_TAB
#undef IS_TAB_AT
#undef IS_Z
#undef IS_Z_AT
#undef JOIN
#undef MAPPING_END_EVENT_INIT
#undef MAPPING_NODE_INIT
#undef MAPPING_START_EVENT_INIT
#undef MAX_FILE_SIZE
#undef MAX_NUMBER_LENGTH
#undef MOVE
#undef NODE_INIT
#undef NULL_STRING
#undef OUTPUT_BUFFER_SIZE
#undef OUTPUT_RAW_BUFFER_SIZE
#undef PEEK_TOKEN
#undef POP
#undef PUSH
#undef QUEUE_DEL
#undef QUEUE_EMPTY
#undef QUEUE_INIT
#undef QUEUE_INSERT
#undef READ
#undef READ_LINE
#undef SCALAR_EVENT_INIT
#undef SCALAR_NODE_INIT
#undef SCALAR_TOKEN_INIT
#undef SEQUENCE_END_EVENT_INIT
#undef SEQUENCE_NODE_INIT
#undef SEQUENCE_START_EVENT_INIT
#undef SHIM
#undef SKIP
#undef SKIP_LINE
#undef SKIP_TOKEN
#undef STACK_DEL
#undef STACK_EMPTY
#undef STACK_INIT
#undef STACK_LIMIT
#undef STREAM_END_EVENT_INIT
#undef STREAM_END_TOKEN_INIT
#undef STREAM_START_EVENT_INIT
#undef STREAM_START_TOKEN_INIT
#undef STRING
#undef STRING_ASSIGN
#undef STRING_DEL
#undef STRING_EXTEND
#undef STRING_INIT
#undef TAG_DIRECTIVE_TOKEN_INIT
#undef TAG_TOKEN_INIT
#undef TOKEN_INIT
#undef VERSION_DIRECTIVE_TOKEN_INIT
#undef WIDTH
#undef WIDTH_AT
