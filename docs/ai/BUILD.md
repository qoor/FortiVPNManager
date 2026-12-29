# 빌드

적용 범위: **빌드 실행과 빌드 설정 수정**

## 1. build script

| 구분 | 내용 | 근거 |
|---|---|---|
| 감시 파일 (`rerun-if-changed`) | 파일이 바뀌면 다시 컴파일한다. 파일이 없으면 빌드마다 다시 컴파일한다 | 실측: cargo 1.100.1 |
| 경고 | `warnings = "deny"` 에서도 build script 의 경고로는 빌드가 실패하지 않는다 | 실측: cargo 1.100.1 |
| 환경 변수 | build script 가 넘긴 환경 변수 값은 빌드 폴더에 평문으로 남는다 | 실측: cargo 1.100.1 |
| dotenvy 오류 | 줄 형식 오류 문구에 그 줄의 내용이 들어 있다 | 실측: dotenvy 0.15.7 |

## 2. macOS

| 구분 | 내용 |
|---|---|
| Xcode 스크립트의 SYSROOT | macOS SDK 경로가 들어 있다. clippy 가 이를 Rust sysroot 로 해석해 표준 라이브러리를 찾지 못하므로, 검사 단계를 실행할 때 SYSROOT 를 제거한다 |

## 3. Windows

| 구분 | 내용 | 근거 |
|---|---|---|
| OpenConnect 빌드 환경 | `C:\msys64` 의 MSYS2 UCRT64 로 고정한다. PATH 의 bash 는 Git Bash 나 WSL 일 수 있다 | `C:\msys64` 는 MSYS2 설치 프로그램의 기본 폴더이고 GitHub Windows runner 의 설치 위치이다 |
| MSYS2 UCRT64 환경 값 | MSYS2 셸 설정(`/etc/profile`)이 지정한다. 빈 환경(`env -i`)에서 빌드하면 직접 지정해야 한다 | |
| | ACLOCAL_PATH 가 없으면 pkg.m4(`/ucrt64/share/aclocal`)를 찾지 못해 autoconf 가 실패한다 | |
| | COMSPEC 이 없으면 windres 같은 Windows용 도구의 하위 명령 실행이 실패한다 | |
| mingw-w64 최신 헤더 | `sec_api/stdlib_s.h` 가 없고 `stdlib.h` 로 합쳐졌다 | |
| ftpmirror.gnu.org | 요청마다 다른 GNU 미러로 넘긴다. 인증서가 호스트 이름과 맞지 않는 미러가 있다 | 실측: 2026-12-08 CI Rust(Windows), mirror.keystealth.org, curl 오류 60 |
