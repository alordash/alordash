python -c "
import functools, http.server as s
s.SimpleHTTPRequestHandler.extensions_map['.mjs'] = 'text/javascript'
s.test(HandlerClass=functools.partial(s.SimpleHTTPRequestHandler, directory='dist'), port=8000)
"
