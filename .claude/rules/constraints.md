---
paths:
  - "system/**"
  - "user/**"
  - "common/**"
  - "packaging/**"
---

# 연결 관리
- 같은 계정의 동시 세션 허용
- getaddrinfo: 마지막 라벨이 숫자인 이름을 IPv4 주소로 해석
  - 예: 10.1.2, 0x7f000001
  - 근거: RFC 3696 2절, 실측 없음
- 회사 VPN 서버: 분할 터널 한정
  - IPv6 주소·route 미제공
  - DNS 서버 미제공
  - VPN 서버 주소: 분할 대역 밖
  - 실측: macOS 세션의 터널 장치, routing table, VPN DNS 설정

# OTP
- OTP 유효시간 약 60초
- OTP 요청부터 메일 도착까지 걸린 시간: 0.6~5.2초, 중앙값 1.7초
  - 실측: macOS 266건
- 메일 도착 후 감지까지 걸린 시간: 3.0~11.7초, 중앙값 4.2초
  - 방식: Gmail API 폴링
  - 실측: macOS 266건

# Google
- Gmail 새 메일 알림: Pub/Sub로 전달
  - 드물게 지연·누락 가능
  - 사용자당 초당 1건을 넘는 알림: 폐기
  - 사용자 기기의 설치형 앱: 폴링 권장
  - 근거: Google Gmail push 문서
- Gmail 기록 조회(history.list): 새 메일을 기다리는 기능 없음
  - 근거: Google Gmail API 문서
- Gmail API 사용 한도 초과 응답: 403 또는 429
  - 403의 사용 거부와 구분: 응답의 reason 값
  - 근거: Google Gmail API 오류 문서
- token 갱신의 invalid_grant 응답: refresh token의 무효·만료·철회
  - 근거: RFC 6749 5.2절
- refresh token이 무효가 되는 경우
  - 사용자의 권한 철회
  - 6개월 미사용
  - Gmail 권한이 있는 token의 Google 비밀번호 변경
  - 계정·client당 100개 초과 시 가장 오래된 token
  - 근거: Google OAuth 문서
- HTTP Date 헤더: 초 단위
  - 근거: RFC 9110
- 브라우저의 요청 없는 연결: 페이지를 열 때 미리 열고 요청 없이 닫음
  - 실측: macOS Chrome 159, 창 없는 실행, 처음 연 페이지 6회 모두 2개

# openconnect
- 끊김 감지
  - 어댑터가 꺼지면 즉시 감지
  - 게이트웨이와의 통신만 끊기면 약 20초 뒤 감지
  - 재시도 중에도 터널 어댑터는 Up 상태 유지
  - 끊김 확인: 콜백·종료 코드 기준
- 감지 뒤 내부 재접속
  - 실측(macOS): 통신이 끊긴 동안 TCP 연결 약 75초 대기 후 실패
  - 회사 VPN 서버: 끊긴 세션의 재접속 거부
    - 서버 응답: "reconnect-after-drop is not allowed"
  - 결과: 세션 종료 후 앱의 새 로그인으로 복구
  - 재접속 시간 0초 설정에서도 재접속 1회 시도
    - 근거: openconnect 소스(ssl.c), 실측 없음
- logout
  - logout 요청의 응답은 가짜 cookie에도 같아 성공 여부 판단 불가
  - 세션 정보 요청 응답으로 판단 가능: 터널이 열린 세션 403, 끝난 세션 302
  - 시간 제한 부재
    - 통신이 끊긴 동안 계속 대기
    - 실측(macOS): 통신 복구 후 약 24초 뒤 완료
  - 취소 명령: logout 후 종료
  - detach 명령: logout 없이 종료
  - 근거: openconnect 소스(mainloop.c), 실측 없음
- 라이브러리
  - 스크립트 없이 연 터널 장치 미닫힘
    - 대상: macOS
    - Windows Wintun 어댑터: 라이브러리가 닫음
      - 근거: openconnect 소스(tun-win32.c), 실측 없음
  - 본문 잘림 + TLS 종료 시 무한 반복·취소 무시
  - 재연결 전 VPN 서버 route 갱신 불가
  - 비정상 종료 시 대기 패킷 미해제
  - 터널 준비 처리가 장치를 열지 못한 경우: 라이브러리가 스크립트 없이 직접 장치 열기 시도
    - macOS: 그 장치 미닫힘
    - 근거: openconnect 소스(mainloop.c, tun.c), 실측 없음
- fortinet 프로토콜
  - 분할 대역 제공 시: netmask 미제공
  - 분할 대역 미제공 시: netmask 0.0.0.0
    - 뜻: 전체 터널
  - 로그인 양식 이름: _login
  - OTP 양식 이름: _challenge
  - 근거: openconnect 소스(fortinet.c), 실측 없음

## Windows
- 프로세스 강제 종료
  - 터널 어댑터의 숨은 상태 잔류, 다음 실행 시 삭제
  - 실행마다 다른 어댑터 이름
  - 강제 종료 직후 재로그인 가능
- Wintun 로그 콜백
  - 대상 세션: 프로세스 전체에 포인터 하나, 잠금 없음
  - 다시 연결로 두 세션이 겹치면 한 세션의 정리가 다른 세션의 포인터를 비움
  - Helper 비정상 종료 시 우선 확인 대상

# 앱↔Helper 통신

## macOS
- C 수준 XPC: 듣는 쪽은 상대의 첫 메시지가 도착할 때 연결을 인지
- 등록되지 않은 이름으로의 연결: 메시지를 보내기 전에도 종료 통지 수신
- XPC 연결의 수신 처리가 끝나지 않은 동안: 그 연결의 보내기도 정지
  - 실측: 수신이 멈춘 연결에서 약 7개 뒤부터 미전달, 수신 재개 후 전부 전달
- 상대 수신 큐가 찬 XPC 연결: send barrier 블록 미실행
  - 닫기를 barrier에 둔 연결: 상대가 받을 때까지 미종료
  - 닫은 쪽에 밀린 메시지와 연결 잔류
- 끝난 XPC 연결과 보낸 메시지가 없는 XPC 연결: send barrier 블록 실행
- XPC 응답과 Helper→앱 메시지(event·output) 사이 순서 미보장
- XPC 연결 일시 정지(xpc_connection_suspend): 처리기 호출과 송신 큐의 메시지 전송 모두 중지
  - 근거: macOS SDK xpc/connection.h
- send barrier: 송신 큐 기준으로 앞선 송신 뒤에 실행
  - 실행 시점: 앞선 송신의 송신 큐 이탈 시, 상대 수신 전
  - 근거: macOS SDK xpc/connection.h
  - 실측: 수신이 멈춘 연결에서 barrier 기준 9~13개 송신 완료

## Windows
- 스레드의 입출력 대기 확인(GetThreadIOPendingFlag): 입출력이 없는 스레드도 대기 중으로 응답
  - 실측: Windows 10.0.26300, 빈 스레드 1000개 중 999개

### named pipe
- 실측 환경: Windows 10.0.26300
- 시스템 계정 전용 권한의 pipe: 다른 계정의 프로그램은 같은 이름의 연결 지점 추가 생성 불가
- 연결 직후 끊은 클라이언트: interprocess의 접속 받기가 오류 없이 다음 연결 대기
- interprocess 서버 pipe: overlapped 방식으로 생성
  - 근거: interprocess 2.4 소스
- flush: 상대가 보낸 내용을 다 읽을 때까지 대기
  - flush 없이 닫은 pipe: 상대가 읽지 않은 내용 폐기 가능
  - 근거: interprocess 문서
  - 실측 없음
- 송신 시간 제한 설정: 없음
  - 근거: Microsoft CreateNamedPipe·SetNamedPipeHandleState 문서
- 버퍼가 가득 찬 쓰기: 상대가 읽을 때까지 미완료
  - 동기 쓰기: 대기
  - overlapped 쓰기: 미완료 상태로 즉시 반환
  - 근거: Microsoft CreateNamedPipe·WriteFile 문서
  - 실측: 읽지 않는 상대에게 pipe 버퍼의 2배 쓰기 시 미완료
- 요청한 버퍼 크기(1MiB + 4바이트): 적용됨
  - 실측: 최대 길이 메시지 뒤 다음 송신 성공, 512바이트 요청 시 실패
- 쓰기 대기 중 상대가 연결을 닫음: 그 쓰기 ERROR_BROKEN_PIPE로 실패
  - 실측
- 상대가 이미 닫은 pipe의 읽기: 시작 단계에서 실패
  - 실측
- handle 복사본이 남은 pipe의 닫기: 상대의 연결 끝 미수신
  - 실측: 복사본을 쥔 연결의 닫기 시험 정지
  - 실측: 복사본 미유지 후 같은 시험 통과
- byte 모드의 0바이트 쓰기: 상대의 대기 중인 읽기 미종료
  - ReadFile 문서: pipe의 TRUE + 0바이트는 상대의 0바이트 쓰기
  - 실측
- overlapped 쓰기의 버퍼와 OVERLAPPED 구조: 쓰기 완료까지 유지 필요
  - pipe 핸들 닫기 전 진행 중 I/O 취소·완료 대기 필요
  - 근거: Microsoft WriteFile 문서
- PIPE_NOWAIT: LAN Manager 2.0 호환용, 비동기 목적 사용 금지 권고
  - 근거: Microsoft CreateNamedPipe 문서

# 로그

## macOS
- OS 로그 기록: C·Objective-C 파일 없이 os_log_create와 _os_log_impl 직접 호출로 가능

## Windows
- %ProgramData% 아래 폴더: 일반 사용자의 하위 파일·폴더 생성 가능
- junction 생성: 관리자 권한 불필요
- Rust 표준 라이브러리의 폴더 판별: junction은 폴더에서 제외

# 비밀값 저장소

## Windows
- Credential Manager의 동작 계정
  - SSH 세션: 목록 조회 실패
    - 실측: 오류 1312
- Credential Manager 항목 크기 상한: 2560바이트
  - 실측: 2560바이트 저장 성공
  - 실측: 2561바이트 저장 실패, 오류 1783

# 네트워크 설정

## macOS
- route 명령의 변경 거부: 종료 코드 0
  - 이미 있는 route 추가: stderr에 "File exists" 출력
  - 없는 route 삭제: stderr에 "not in table" 출력
  - 실측: 192.0.2.1 host route의 lo0 추가·삭제 반복
- route change의 장치 route → router route 변경: GATEWAY 플래그 미설정
  - 변경 뒤 플래그: CLONING, 장치 직접 연결 route의 플래그
  - 실측: 192.0.2.0/24 lo0 route를 기본 router로 변경, 처음부터 router로 넣은 route와 플래그 비교

## Windows
- IP 인터페이스 설정 변경의 IPv4 행: SitePrefixLength 0 필수
  - 근거: Microsoft SetIpInterfaceEntry 문서
- 변경 알림 등록 취소: 실행 중인 알림 콜백 완료까지 대기
  - 근거: Microsoft CancelMibChangeNotify2 문서의 콜백 스레드 호출 시 교착 설명
  - 실측 없음

# 예외 규칙

## macOS
- networksetup 저장 additional routes 내 macOS 자체 추가 항목 부재
- macOS 자체 route(자기 IP /32, 169.254.0.0/16)는 실행 중 routing table에만 존재, networksetup 미표시

## Windows
- persistent route
  - 다시 시작한 뒤에도 유지
  - 어댑터 끄면 제외, 다시 켜면 자동 복귀
  - VPN 정상 종료·강제 종료 뒤에도 유지

# 파일 변경 알림

## macOS
- FSEvents 알림 범위: 감시 폴더 아래 전체
  - 하위 폴더 알림 거르기: notify의 프로세스 내 처리
- 홈 폴더 감시 CPU 시간: 120초 기준 실측 165.5ms
- 저장 시작 후 첫 알림: 실측 중앙값 약 12ms
- 한 번 저장의 첫~마지막 알림 간격: 실측 최대 19.2ms
  - 대상: 이름 바꾸기 저장

## Windows
- 한 번 저장의 첫~마지막 알림 간격: 실측 최대 8.7ms
- 감시 폴더 자체 이동: 알림 미발생
- 감시 폴더의 빈 폴더 삭제: 알림 미발생
- 이동된 감시 폴더: 감시 유지
- 폴더 감시 중 상위 폴더 이름 변경·이동: 액세스 거부
  - 상위 폴더 삭제 가능

# 화면·잠자기 알림

## macOS
- NSWorkspace 화면 알림: NSApplication 실행 중인 프로그램에만 도착
  - 실측: macOS 27.2.1, NSApplication 없이 run loop만 실행한 프로그램의 화면 꺼짐·켜짐 미수신
  - NSApplication 생성 전 다른 스레드에서 등록: 유효
    - 실측: 화면 꺼짐 수신
- 화면 잠금·해제 알림: 분산 알림 com.apple.screenIsLocked·com.apple.screenIsUnlocked
  - Apple 문서에 없는 알림
  - 비활성 앱에도 도착
    - 실측: macOS 27.2.1, 잠금 알림
- 알림 도착 스레드: main 스레드

## Windows
- 화면 잠금·해제 알림: 창으로만 수신
  - 근거: Microsoft WTSRegisterSessionNotification 문서
- 화면 꺼짐·켜짐 알림(GUID_SESSION_DISPLAY_STATUS): 사용자 세션의 프로그램에만 도착
  - 근거: Microsoft Power Setting GUIDs 문서
  - 세션 0(서비스, SSH 세션): 등록 단계에서 거부
    - 실측: Windows 10.0.26300, 오류 87
    - 실측: 같은 창의 잠금·잠자기 알림 등록은 성공
  - 사용자 세션: 등록 직후 현재 화면 상태 도착
    - 실측: Windows 10.0.26300, 꺼진 화면의 꺼짐 알림
- S0 대기 모드의 잠자기 알림: 신청한 프로그램에만 도착
  - 근거: Microsoft Desktop Activity Moderator 문서

# Windows UI
- NativeAOT 빌드: 코드에서 테마 리소스 CornerRadius 형 변환 시 InvalidCastException
  - 다른 값 형식 리소스(Thickness, double 등)의 같은 문제 여부 미확인
  - 대안: XAML Style·ThemeResource로 지정

# 로그인 시 열기

## Windows
- 실측 환경: Windows 10.0.26300, 설정 › 앱 › 시작 프로그램
- 시작 앱의 켬·끔 기록: 현재 사용자 Explorer\StartupApproved\Run 키의 앱 이름 값
  - 공식 문서 없음
- 값 형식: 12바이트 REG_BINARY
- 설정 앱에서 켬: 첫 바이트 02, 나머지 0
- 설정 앱에서 끔: 03 00 00 00과 끈 시각 FILETIME
- 값 없음: 설정 앱 표시 켬
  - 설정 앱을 다시 열어도 Windows의 값 재생성 없음
- HKLM 같은 키의 값 06: 켬
- 빌드 26200 설정 앱의 값 00·01: 외부 자료(DLEAPP) 한정
  - 실측 없음

# macOS 서비스·설치
- launchd 작업 종료: 같은 프로세스 그룹의 남은 프로세스도 종료
  - 해제 설정: AbandonProcessGroup
  - 근거: launchd.plist 문서, 실측 없음
- 번들 밖 launchd plist의 상태 조회(SMAppService statusForLegacyURL): 없는 파일은 NotRegistered
  - 실측: macOS 27.2.1

# Windows 서비스·설치
- 서비스 시작 기한: 서비스 프로세스의 서비스 관리자 연결 기본 30초
  - 기한 초과 시 서비스 시작 실패
  - MSI의 대기 안 함 설정(Wait="no")도 "시작 중" 보고까지 대기
- 서비스 시작 기한 변경: PC 전체 설정(ServicesPipeTimeout) 한정
  - 재부팅 뒤 반영
- 연결 기한 초과 실패(1053): 다음 시작 요청 방해 없음
  - 실측: 실패 2회 뒤 3번째 요청 성공
- "시작 중" 예상 대기 시간 초과: 서비스 관리자의 서비스 종료·기록 없음
  - 실측: 예상 대기 시간 5초, 102초 동안 "시작 중" 유지
  - 이후 "실행 중" 보고: 정상 반영
- 제어를 받지 않는 "시작 중" 서비스의 중지 요청: 오류 1052로 거절
  - 실측
- 서비스 상태 변경 알림(NotifyServiceStatusChange): 요청한 상태에 이미 있는 서비스는 즉시 알림
  - 실측: Windows 10.0.26300, 실행 중인 RpcSs의 "실행 중" 알림 요청
- "종료 전" 통지를 받는 서비스: "종료" 통지 미수신
  - 근거: Microsoft HandlerEx 문서
- Helper가 실행한 설치 프로그램: 시스템 계정 실행
- 설치 패키지가 실행하는 프로그램: 시스템 계정 실행
  - 사용자 세션의 사용자 권한 앱 실행 불가
- 프로세스 번호: 끝난 뒤 재사용 가능
- sysinfo 프로세스 시작 시각: 초 단위

# 빌드
- build script의 감시 파일(rerun-if-changed)
  - 파일 변경: 다시 컴파일
  - 파일 없음: 빌드마다 다시 컴파일
  - 실측: cargo 1.100.1
- build script의 경고: `warnings = "deny"`에서도 빌드 성공
  - 실측: cargo 1.100.1
- build script가 넘긴 환경 변수 값: 빌드 폴더에 평문으로 남음
  - 실측: cargo 1.100.1
- dotenvy의 줄 형식 오류 문구: 그 줄의 내용 포함
  - 실측: dotenvy 0.15.7

## macOS
- Xcode 스크립트 환경의 SYSROOT: macOS SDK 경로
  - clippy: Rust sysroot로 해석, 표준 라이브러리 미발견
  - 대응: 검사 단계 실행 시 SYSROOT 제거

## Windows
- MSYS2 UCRT64 환경 값: MSYS2 셸 설정(/etc/profile)이 지정
  - 빈 환경(env -i)에서 빌드 시 직접 지정 필요
  - ACLOCAL_PATH: 없으면 pkg.m4(/ucrt64/share/aclocal) 미발견, autoconf 실패
  - COMSPEC: 없으면 Windows용 도구(windres 등)의 하위 명령 실행 실패
- mingw-w64 최신 헤더: sec_api/stdlib_s.h 없음, stdlib.h로 통합
- ftpmirror.gnu.org: 요청마다 다른 GNU 미러로 넘김
  - 인증서가 호스트 이름과 맞지 않는 미러 존재
  - 실측: 2026-12-08 CI Rust(Windows), mirror.keystealth.org, curl 오류 60

# GitHub
- releases/latest: 초안 릴리스 미포함
- releases/latest: 사전 공개 릴리스 미포함
- Actions macOS arm64 실행 환경 부족 시 job 미배정 취소 가능
  - 릴리즈 workflow: pkg job 취소 시 게시 단계 미실행
  - 대응: 실패 job 재실행
