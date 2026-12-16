p='crates/azazel-ai/tests/it/oauth.rs'
s=open(p,encoding='utf8',newline='').read()
import re
a=s.index('"error_description": "bad r')
b=s.index('\n',s.index('t-1 and a%74-1',a))
s=s[:a]+'"error_description": "bad r\nt-1 and s3%2Fcret%2B and s3%2fcret%2b and \u{202e}x\u{200b}y"'+s[b:]
open(p,'w',encoding='utf8',newline='').write(s)
