---
# 경로는 저장소 루트 기준이다.
repository: FortiVPNManager

modules:
  - name: system
    path: system
  - name: user
    path: user
  - name: ui
    path: user/ui
  - name: common
    path: common

branches:
  base: restructure  # 기준 브랜치
---

# 프로젝트 정보

저장소명, 모듈명, 브랜치명처럼 이 저장소의 이름과 짧은 값만 위 front matter 에 둔다. 다른 문서는 `branches.base` 처럼 키 이름으로 참조한다.

- 규칙, 절차, 명령은 여기에 쓰지 않고 목적에 맞는 문서에 쓴다.
- 모듈의 역할과 구조는 `docs/ARCHITECTURE.md` 에 있다.
