#!/usr/bin/env bash
# Stand-in for `claude -p --output-format json`: reads the card, answers with
# one `say` intention and fixed usage, so the whole stack can be smoke-tested
# without spending any tokens.
cat > /dev/null
printf '%s' '{"is_error":false,"result":"{\"intentions\":[{\"type\":\"say\",\"text\":\"Je suis la.\"},{\"type\":\"note\",\"text\":\"smoke test\"}]}","usage":{"input_tokens":120,"output_tokens":30,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}'
