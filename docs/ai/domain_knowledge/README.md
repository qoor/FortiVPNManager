# 도메인 지식

코드만 보고는 알기 어려운 결정과 이유, 외부 제약을 기능별로 모은다. 작업하는 기능에 해당하는 문서만 읽는다.

| 문서 | 읽을 시점 |
|---|---|
| [common/app_helper_link.md](common/app_helper_link.md) | 앱과 Helper 사이의 연결, 메시지, 송수신, 앱의 Helper 기동과 중지를 설계하거나 고칠 때 |
| [common/log.md](common/log.md) | 앱 / Helper 의 로그 기록, 보관, 전달을 설계하거나 고칠 때 |
| [common/update.md](common/update.md) | 업데이트 확인, 준비, 설치, 앱 다시 열기를 설계하거나 고칠 때 |
| [system/helper_service.md](system/helper_service.md) | Helper 의 서비스 실행과 중지, 상태 보고, 재시작, 설치 패키지의 서비스 등록을 설계하거나 고칠 때 |
| [system/vpn_connection.md](system/vpn_connection.md) | VPN 세션, openconnect 사용, VPN 서버와의 로그인과 재접속을 설계하거나 고칠 때 |
| [system/network.md](system/network.md) | 터널 설정, 예외 route, 네트워크 변화 감시를 설계하거나 고칠 때 |
| [system/operation_state.md](system/operation_state.md) | Helper 운영 상태 기록을 설계하거나 고칠 때 |
| [user/auth.md](user/auth.md) | OTP 메일 확인, Google 계정, VPN 계정, 비밀값 보관을 설계하거나 고칠 때 |
| [user/config.md](user/config.md) | config.yaml, 앱 상태 파일, 설정 저장과 감시, 로그인 시 열기를 설계하거나 고칠 때 |
| [user/connection_policy.md](user/connection_policy.md) | 스케줄, 자리 비움, 잠자기와 깨어남 처리를 설계하거나 고칠 때 |
