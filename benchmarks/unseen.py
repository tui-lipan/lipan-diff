"""Frozen full-file holdout for lipan-diff issue #1."""

from pathlib import Path


# Read raw Git blobs, including mixed line endings and unterminated rows.
CPYTHON = ("0fb18b02c8ad56299d6a2910be0bab8ad601ef24",
           "60403a5409ff2c3f3b07dd2ca91a7a3e096839c7")
CURL = ("a3bd1dda12ec79cd63e0d81df4ec4b1fbbbcfa1b",
        "b1ef0e1a01c0bb6ee5367bd9c186a603bde3615a")

PYTHON_FILES = {
    "clinic": [
        "Modules/clinic/posixmodule.c.h",
        "Modules/clinic/_winapi.c.h",
        "Modules/clinic/_opcode.c.h",
        "Modules/clinic/_collectionsmodule.c.h",
        "Modules/clinic/_testclinic.c.h",
    ],
    "generated": [
        "configure",
        "Modules/unicodedata_db.h",
        "Lib/pydoc_data/topics.py",
        "Include/internal/pycore_unicodeobject_generated.h",
        "Objects/unicodetype_db.h",
    ],
    "repeated": [
        "Lib/test/test_patma.py",
        "Lib/test/test_copy.py",
        "Lib/test/test_getpath.py",
        "Lib/test/test_asyncgen.py",
        "Lib/test/test_syntax.py",
    ],
    "objects": [
        "Objects/dictobject.c",
        "Objects/typeobject.c",
        "Objects/listobject.c",
        "Objects/unicodeobject.c",
        "Objects/frameobject.c",
    ],
    "eof": [
        "PCbuild/_decimal.vcxproj.filters",
        "Tools/msi/msi.props",
        "Parser/peg_api.c",
        "PCbuild/build.bat",
        "Mac/BuildScript/resources/ReadMe.rtf",
    ],
}

CURL_FILES = {
    "library": [
        "lib/setopt.c",
        "lib/vssh/libssh2.c",
        "lib/cookie.c",
        "lib/multi.c",
        "lib/vtls/gtls.c",
    ],
    "crlf": [
        "winbuild/README.md",
        "tests/data/test31",
        "tests/data/test1700",
        "tests/data/test1387",
        "tests/data/test1388",
    ],
    "small": [
        "lib/curl_sha512_256.c",
        "lib/file.c",
        "lib/vauth/krb5_sspi.c",
        "lib/curl_rtmp.c",
        "lib/headers.c",
    ],
    "tiny": [
        "docs/cmdline-opts/libcurl.md",
        "docs/libcurl/curl_version.md",
        "docs/cmdline-opts/tls13-ciphers.md",
        "docs/libcurl/curl_url_cleanup.md",
        "docs/libcurl/curl_free.md",
    ],
}


def pairs(cpython, curl):
    for repo, commits, groups in ((cpython, CPYTHON, PYTHON_FILES), (curl, CURL, CURL_FILES)):
        for group, paths in groups.items():
            for path in paths:
                yield f"{group}-{Path(path).name}", repo, [(rev, path) for rev in commits]
