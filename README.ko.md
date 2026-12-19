<div align="center">

# SpaceVisualizer

**SpaceSniffer 스타일의 중첩 Squarified 트리맵과 TreeSize Free 스타일의 계층형 폴더 트리를 결합하고, Obsidian + Aurora Glass 모던 UI로 설계한 Rust 네이티브 고속 Windows 디스크 용량 분석기입니다.**

[![Release](https://img.shields.io/github/v/release/Neon3579/SpaceVisualizer?style=flat-square&color=5b8def)](https://github.com/Neon3579/SpaceVisualizer/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20(64--bit)-0078D6?style=flat-square)](https://github.com/Neon3579/SpaceVisualizer/releases/tag/v0.3.0)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?style=flat-square&logo=rust&logoColor=white)](Cargo.toml)

[English](README.md) | **한국어**

</div>

---

## 다운로드

설치 과정 없이 바로 실행할 수 있는 단일 실행 파일은 [Releases 페이지](https://github.com/Neon3579/SpaceVisualizer/releases/tag/v0.3.0)에서 받을 수 있습니다.

- **최신 실행 파일**: [space_visualizer.exe (v0.3.0)](https://github.com/Neon3579/SpaceVisualizer/releases/download/v0.3.0/space_visualizer.exe)
- **외부 DLL 의존성 없음**: `x86_64-pc-windows-gnullvm` + `link-self-contained=yes` 빌드로 `libgcc`, `libwinpthread`, Visual C++ 재배포 패키지 없이 Windows 10/11 기본 시스템 DLL과 UCRT만 사용합니다.
- **시스템 요구사항**: Windows 10 / 11 (64-bit), OpenGL 지원 그래픽 드라이버
- **SHA-256 (`v0.3.0`)**: `EE5F6AEDF685BB9BEBEDA624801B871F1F712992ADE61FB070FD8D59C9469515`

## 주요 기능

- **고속 병렬 스캔 엔진 (`rayon` + `crossbeam-channel`)**
  - 멀티코어 병렬 디렉토리 탐색 및 스캔 중 실시간 트리맵 프리뷰 갱신
  - Windows NTFS 심볼릭 링크·정션(Reparse Point) 무한 루프 및 중복 계산 방지
  - 권한 제한 시스템 폴더 안전 건너뛰기 및 스캔 제외 패턴(`node_modules`, `.git`, `target` 등) 설정 지원
- **모던 드라이브 대시보드 & 드래그 앤 드롭**
  - Win32 API(`GetDiskFreeSpaceExW`, `GetVolumeInformationW`) 기반 원형 도넛 게이지 드라이브 카드
  - 탐색기에서 폴더를 앱 창에 **드래그 앤 드롭**하면 즉시 스캔 시작
  - OneDrive Known Folder Move 환경까지 자동 대응하는 빠른 스캔(다운로드/문서/바탕화면/AppData 등)
- **SpaceSniffer 스타일 인터랙티브 중첩 트리맵 & 모션**
  - Bruls–Huizing–van Wijk Squarified Treemap + GPU 메쉬 쿠션 쉐이딩
  - 트리맵 줌 모핑, 글라이딩 호버/선택 링, 회전 쉐브론, 도넛 스위프 등 부드러운 60fps+ 모션 (설정에서 ON/OFF 가능)
  - **다중 선택(Multi-Selection)**: 트리맵 위 **드래그 영역 선택(Marquee)**, **`Ctrl + 클릭`** 개별 토글, **`Shift + 클릭`** 범위 선택, **`Ctrl + A`** 전체 선택
- **통합 좌측 레일 (폴더 트리 · 파일 유형 도넛 · 큰 파일 Top 50)**
  - 폴더 트리·큰 파일 목록에서도 `Ctrl`/`Shift` 클릭 및 `↑/↓`(+ `Shift`) 키보드 다중 선택 지원
  - 우클릭 배치 컨텍스트 메뉴, 플로팅 다중 선택 독, 일괄 경로 복사(`Ctrl + C`) 및 **일괄 휴지통 이동(`Delete`)**
- **인라인 검색 & 필터링**
  - 검색창에서 확장자·용량·유형 조건을 조합해 즉시 필터링 (`*.mp4`, `>100MB` 등)
- **환경 설정 & 다국어 (English / 한국어 / 日本語)**
  - 첫 실행 시 Windows 시스템 표시 언어 자동 감지 (`GetUserDefaultUILanguage`)
  - 설정은 `%APPDATA%\SpaceVisualizer\settings.json`에 자동 저장
  - 용량 단위(Windows / IEC / SI), 테마(다크/라이트), 색상 팔레트, 타일 밀도, 모서리 스타일, 스레드 수, 터미널 종류 등 세부 커스터마이징 지원

## 소스 빌드 및 실행

```powershell
git clone https://github.com/Neon3579/SpaceVisualizer.git
cd SpaceVisualizer

# 릴리즈 빌드
cargo build --release

# 실행 (홈 대시보드로 시작)
.\target\x86_64-pc-windows-gnullvm\release\space_visualizer.exe

# 특정 폴더를 지정하여 바로 스캔하며 시작
.\target\x86_64-pc-windows-gnullvm\release\space_visualizer.exe "C:\Users"
```

> `.cargo/config.toml`은 독립 실행 파일 생성을 위해 `x86_64-pc-windows-gnullvm`, `rust-lld`, `-C link-self-contained=yes`를 기본값으로 사용합니다.

## 단축키

| 단축키 | 동작 |
| --- | --- |
| `드래그` / `Ctrl + 클릭` / `Shift + 클릭` | 트리맵 및 목록 다중 선택 / 범위 선택 |
| `Ctrl + A` / `Ctrl + C` / `Delete` | 전체 선택 / 선택 경로(들) 복사 / 선택 항목 휴지통 이동 |
| `Ctrl + F` / 폴더 드래그 앤 드롭 | 검색창 즉시 포커스 / 창에 폴더를 놓아 바로 스캔 |
| `더블클릭` / `Enter` | 폴더 내부로 확대(드릴다운) 또는 파일 탐색기에서 열기 |
| `↑` `↓` `←` `→` (`Shift` 조합) | 목록 키보드 탐색 · 폴더 펼침/접기 · 범위 확장 |
| `Backspace` / `Alt + ↑` | 상위 폴더로 이동 |
| `Alt + ←` / `Alt + →` (또는 마우스 측면 버튼) | 탐색 기록 뒤로 / 앞으로 |
| `F5` | 현재 루트 다시 스캔 |
| `Ctrl + ,` | 환경 설정 열기 / 닫기 |
| `Esc` | 팝오버 닫기 / 활성 필터 초기화 / 선택 해제 |

## 기술 스택

| 영역 | 크레이트 / API |
| --- | --- |
| UI & 렌더링 | `eframe` / `egui` 0.31 (`glow` OpenGL 백엔드) |
| 병렬 처리 | `rayon` 1.10, `crossbeam-channel` 0.5 |
| Windows 연동 | `windows-sys` 0.59, `rfd` 0.15, `trash` 5.2 |
| 직렬화 & 시간 | `serde` / `serde_json`, `chrono` |
