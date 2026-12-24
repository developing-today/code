# R. J. Creasy (1981): The Origin of the VM/370 Time-Sharing System

- **Track**: Track A (`A772-A774`)
- **Batch**: `21513-b582` (`offset-producer-seat`)
- **Primary Source**: R. J. Creasy, _The Origin of the VM/370 Time-Sharing System_, IBM Journal of Research and Development, Vol. 25, No. 5, September 1981, pp. 483-490 (`https://pages.cs.wisc.edu/~stjones/proj/vm_reading/ibmrd2505M.pdf`).

## 1. Historical Context and Architectural Lineage

Batch prescheduling in the late 1950s and early 1960s improved mainframe utilization at the expense of interactive program development. Drawing on pioneering interactive time-sharing work at M.I.T. (CTSS) and virtual memory concepts from the University of Manchester's Ferranti Atlas (automatic extension of main memory via drum storage), IBM's Cambridge Scientific Center conceived **CP/CMS** in 1964 as a second-generation time-sharing architecture for the System/360 family.

Key evolutionary milestones documented by Creasy (the CP-40 project leader):

1. **CP-40 and CMS (1966)**: Operational on a one-of-a-kind IBM System/360 Model 40 modified at Cambridge with an associative memory hardware device for dynamic address translation (DAT). Originally termed a "pseudo-machine time-sharing system," CP/CMS adopted the "virtual machine" terminology to describe giving each user an isolated, full-machine abstraction.
2. **CP-67 and CMS (1967)**: Rebuilt to exploit the production dynamic address translation hardware of the IBM System/360 Model 67, gaining wide adoption (notably following installation at M.I.T.'s Lincoln Laboratory) for both interactive time-sharing and operating-system performance evaluation/testing.
3. **VM/370 (1972)**: Released for the IBM System/370 family (where virtual memory hardware became standard across models), evolving into continuous production use across more than 2,500 installations by 1981 (and later lineage to z/VM).

## 2. Two-Layer Virtual Machine Separation (CP vs. CMS)

Creasy highlights the clean architectural split between the hypervisor (**Control Program**, CP) and the single-user interactive guest (**Cambridge / Conversational Monitor System**, CMS):

- **Control Program (CP)**: Multiplexes physical hardware into independent virtual machines, intercepting privileged operations and virtualizing address spaces so unmodified guest operating systems and background batch programs can run concurrently without awareness of sharing the host.
- **CMS**: Runs inside each user's virtual machine as a lightweight single-user operating system whose heart is a simple, disk-grouped named file system, avoiding the complexity of multi-user isolation inside the guest itself.
- **Architectural Longevity**: Because VM/370 models a collection of interconnected, independent single-user machines, Creasy noted its structural affinity with emerging networks of personal computers.

## 3. Spec-Gen Systems Design Invariants

- **Strict Isolation Boundary**: Keep resource multiplexing and hardware virtualization in a minimal hypervisor layer (CP) while delegating interactive ergonomics and file-system policy to unprivileged single-tenant guests (CMS).
- **Guest Transparency for Testing**: A faithful virtual machine interface enables running unmodified production OS images side-by-side with experimental kernels for repeatable performance measurement and fault isolation.
