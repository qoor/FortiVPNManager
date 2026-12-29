# 작업 지침

경로는 이 파일이 있는 디렉토리 기준이다.

## 프로젝트 정보

- 작업을 시작할 때 `docs/ai/PROJECT.md` 를 먼저 읽는다. 저장소, 모듈, 기준 브랜치의 이름과 값이 front matter 에 있다.

## 로컬 지침

- `AGENTS.local.md` 가 있으면 작업을 시작할 때 함께 읽고 따른다. git 으로 관리하지 않는, 작업 환경에만 필요한 지침이다.

## 작업 절차

- 기능을 추가하거나 바꿀 때 전체 계획을 제시하기 전에는 수정하지 않는다. 계획을 세우기 위한 코드 읽기는 허용한다.
- 계획에서 문서 수정 항목은 마지막에 두고, 문서 문구 검토는 코드 작업을 마친 뒤 요청한다.
- "진행해", "작업 시작해" 같은 시작 지시를 받기 전에는 수정하지 않는다. 계획 항목 승인과 결정 답변은 시작 지시가 아니다.
- 추가 설명은 결론부터 쓴다.
- 지시 없이 commit, push, tag, Release 를 하지 않는다.
- 다른 세션의 커밋하지 않은 변경을 되돌리거나 stash 하지 않고, 내 commit 에 섞지 않는다.

## 기능 설계

- 기능을 설계하거나 변경 계획을 세우기 전에 `docs/ai/SYSTEM_GUARANTEES.md` 와 `docs/ai/DESIGN_RULES.md` 를 읽고 따른다.

## 모듈 구조

- 모듈이나 디렉토리를 추가하거나 기능 사이의 의존을 바꾸기 전에 `docs/ARCHITECTURE.md` 를 읽고 따른다.

## 도메인 지식

- 기능을 설계하거나 소스를 수정하기 전에 `docs/ai/domain_knowledge/README.md` 에서 해당 기능의 문서를 찾아 읽는다.

## 코드 작성

- 소스를 수정하기 전에 `docs/ai/CODING_RULES.md` 를 읽고 따른다.

## UI

- 화면, 문구, 설치 화면을 설계하거나 고치기 전에 `docs/ai/UI_RULES.md` 를 읽고 따른다.

## 빌드

- 빌드하거나 빌드 설정을 고치기 전에 `docs/ai/BUILD.md` 를 읽고 따른다.

## 이슈 재현

- 이슈의 원인을 분석하거나 수정하기 전에 `docs/ai/ISSUE_REPRODUCTION.md` 를 읽고 따른다.

## 검증 / 완료 기준

- 시험을 작성하거나 실행하기 전, 완료를 판단하기 전에 `docs/ai/VERIFICATION.md` 를 읽고 따른다.

## 코드 리뷰

- 코드 리뷰를 요청하기 전에 `docs/ai/REVIEW_REQUEST.md` 를 읽고 따른다.

## 릴리즈

- 버전을 바꾸거나 릴리즈를 준비하기 전에 `docs/ai/RELEASE.md` 를 읽고 따른다.

## 지침 문서

- 지침 문서(`AGENTS.md`, `CLAUDE.md`, `REVIEW.md`, `docs/ai/`)를 추가 / 변경 / 삭제하기 전에 `docs/ai/HARNESS_DOC_RULES.md` 를 읽고 따른다.
